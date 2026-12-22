// Adapted from Proton Stream's account module. See NOTICE.md.
use anyhow::{Context, Result, ensure};
use proton_drive_rs::ProtonDriveClient;
use proton_sdk::{
    account::KeyPassphrases,
    api::{HumanVerification, HumanVerificationCredential, ResponseCode},
    config::ProtonClientConfiguration,
    error::{ProtonApiError, ProtonError},
    login::{self, LoginError, Step},
    session::{PasswordMode, ProtonApiSession, ResumeParameters},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError, RwLock},
};

pub trait Vault: Send + Sync {
    fn put(&self, key: &str, value: &str) -> Result<()>;
    fn load(&self, key: &str) -> Result<Option<String>>;
    fn forget(&self, key: &str) -> Result<()>;
}

pub fn config() -> ProtonClientConfiguration {
    ProtonClientConfiguration::new(concat!("external-drive-read@", env!("CARGO_PKG_VERSION")))
        .with_user_agent(concat!("proton-read/", env!("CARGO_PKG_VERSION")))
}
const ACCOUNT: &str = "read-account";
#[derive(Serialize, Deserialize, Clone)]
struct StoredSession {
    session_id: String,
    username: String,
    user_id: String,
    access_token: String,
    refresh_token: String,
    scopes: Vec<String>,
    /// `1` single password, `2` separate mailbox password — Proton's values.
    password_mode: u8,
    /// Key id → the passphrase that unlocks it. ASCII: they are bcrypt output.
    key_passphrases: HashMap<String, String>,
}
impl StoredSession {
    fn capture(params: ResumeParameters, key_passphrases: HashMap<String, String>) -> Self {
        Self {
            session_id: params.session_id.as_str().to_owned(),
            username: params.username,
            user_id: params.user_id.as_str().to_owned(),
            access_token: params.access_token,
            refresh_token: params.refresh_token,
            scopes: params.scopes,
            // Proton's numbers are 1 and 2.
            password_mode: params.password_mode.to_wire() as u8,
            key_passphrases,
        }
    }

    fn unlock(&self) -> KeyPassphrases {
        self.key_passphrases
            .iter()
            .map(|(id, passphrase)| (id.as_str(), passphrase.as_bytes()))
            .collect()
    }

    fn resume_parameters(&self) -> ResumeParameters {
        ResumeParameters {
            session_id: self.session_id.clone().into(),
            username: self.username.clone(),
            user_id: self.user_id.clone().into(),
            access_token: self.access_token.clone(),
            refresh_token: self.refresh_token.clone(),
            scopes: self.scopes.clone(),
            is_waiting_for_second_factor_code: false,
            password_mode: PasswordMode::from_wire(self.password_mode.into()),
        }
    }
}
pub struct Account {
    pub session: ProtonApiSession,
    pub drive: ProtonDriveClient,
    active: Arc<Mutex<bool>>,
}
impl Account {
    fn attach(session: ProtonApiSession, stored: StoredSession, vault: Arc<dyn Vault>) -> Self {
        let drive = ProtonDriveClient::with_key_passphrases(&session, stored.unlock());
        let active = Arc::new(Mutex::new(true));
        let live = active.clone();
        let template = session.clone();
        session.http().set_on_tokens_refreshed(move |tokens| {
            if let Ok(guard) = live.lock()
                && *guard
            {
                let current = StoredSession::capture(
                    template.resume_parameters_with(tokens),
                    stored.key_passphrases.clone(),
                );
                if let Ok(encoded) = serde_json::to_string(&current) {
                    let _ = vault.put(ACCOUNT, &encoded);
                }
            }
        });
        Self {
            session,
            drive,
            active,
        }
    }
}
impl Account {
    /// Stop saving refreshed tokens. Signing out calls this itself: a request
    /// still running elsewhere may hold the account a little longer.
    fn retire(&self) {
        *self.active.lock().unwrap_or_else(PoisonError::into_inner) = false;
        self.session.http().set_on_tokens_refreshed(|_| {});
    }
}
impl Drop for Account {
    fn drop(&mut self) {
        self.retire();
    }
}

// Use only typed categories and numeric response codes. The API message,
// response details and chained transport errors may contain private data.
fn api_failure(api: &ProtonApiError) -> String {
    use ResponseCode::*;
    let advice = match api.code {
        TooManyRequests => "Too many attempts. Wait before trying again.",
        _ if api.http_status == 429 => "Too many attempts. Wait before trying again.",
        IncorrectLoginCredentials => {
            "Proton rejected the username or password. Check the exact spelling or use your Proton email address."
        }
        HumanVerificationRequired => {
            "Proton requires verification this app cannot complete. Sign in at proton.me first."
        }
        InvalidApp | OutdatedApp => "Proton rejected this app version. Check for an update.",
        Blocked => {
            "Proton temporarily blocked sign-in from this app. Wait or sign in at proton.me first."
        }
        AccountDisabled | AccountDeleted => {
            "This account is unavailable. Check your account at proton.me."
        }
        _ if api.http_status >= 500 => "Proton is unavailable. Try again later.",
        _ => "Proton declined the request. Check sign-in at proton.me.",
    };
    format!(
        "{advice} (HTTP {}, Proton {})",
        api.http_status, api.code as u32
    )
}

fn login_failure(error: &LoginError) -> String {
    match error {
        LoginError::Rejected(api)
        | LoginError::Blocked(api)
        | LoginError::Proton(ProtonError::Api(api)) => return api_failure(api),
        LoginError::WrongCode(api)
            if api.http_status == 429 || api.code == ResponseCode::TooManyRequests =>
        {
            return api_failure(api);
        }
        LoginError::WrongCode(_) => {
            "Proton rejected the verification code. Start sign-in again with a fresh code."
        }
        LoginError::WrongMailboxPassword | LoginError::Proton(ProtonError::KeysLocked) => {
            "Could not unlock account keys. Check the mailbox password."
        }
        LoginError::SecurityKeyOnly => "Security-key-only accounts are not supported.",
        LoginError::Proton(ProtonError::Transport(e)) if e.is_timeout() => {
            "The request to Proton timed out. Try again on a stable connection."
        }
        LoginError::Proton(ProtonError::Transport(e)) if e.is_connect() => {
            "Could not connect securely to Proton. Check your network, VPN and device clock."
        }
        LoginError::Proton(ProtonError::Transport(_)) => {
            "The connection to Proton failed. Try another network."
        }
        LoginError::Proton(ProtonError::Serialization(_)) => {
            "Proton returned an unexpected response. Check for an app update."
        }
        LoginError::Proton(ProtonError::Crypto(_) | ProtonError::InvalidOperation(_)) => {
            "The Proton SDK could not complete secure sign-in. Check for an app update."
        }
        _ => "Unsupported Proton sign-in step. Check for an app update.",
    }
    .into()
}

pub struct Auth {
    pub vault: Arc<dyn Vault>,
    account: RwLock<Option<Arc<Account>>>,
    pending: Mutex<Option<Step>>,
}
impl Auth {
    pub fn restore(vault: Arc<dyn Vault>) -> Result<Self> {
        let account = if let Some(value) = vault.load(ACCOUNT)? {
            let saved: StoredSession =
                serde_json::from_str(&value).context("Cannot read the saved account")?;
            let session = ProtonApiSession::resume(config(), saved.resume_parameters())
                .context("Please sign in again")?;
            Some(Account::attach(session, saved, vault.clone()))
        } else {
            None
        };
        Ok(Self {
            vault,
            account: RwLock::new(account.map(Arc::new)),
            pending: Mutex::new(None),
        })
    }
    pub fn account(&self) -> Option<Arc<Account>> {
        self.account
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
    fn wait_for(&self, step: Option<Step>) -> Option<Step> {
        std::mem::replace(
            &mut *self.pending.lock().unwrap_or_else(PoisonError::into_inner),
            step,
        )
    }
    pub fn cancel(&self) {
        self.wait_for(None);
    }
    pub async fn login(&self, username: &str, password: &str, answer: &str) -> Result<String> {
        ensure!(self.account().is_none(), "Sign out first");
        let result = match self.wait_for(None) {
            Some(Step::SecondFactor(p)) => p.second_factor(answer).await,
            Some(Step::MailboxPassword(p)) => match p.mailbox_password(answer).await {
                Ok(unlocked) => return self.finish(unlocked).await,
                Err(error) => {
                    self.wait_for(Some(Step::MailboxPassword(p)));
                    anyhow::bail!("Mailbox unlock failed. {}", login_failure(&error))
                }
            },
            _ => {
                let credential = HumanVerification::token_from_message(answer)
                    .map(HumanVerificationCredential::captcha);
                login::begin(config(), username, password, credential.as_ref()).await
            }
        };
        match result {
            Ok(Step::Unlock(p)) => {
                self.finish(
                    p.unlock().await.map_err(|e| {
                        anyhow::anyhow!("Account unlock failed. {}", login_failure(&e))
                    })?,
                )
                .await
            }
            Ok(step) => {
                let code = matches!(step, Step::SecondFactor(_));
                self.wait_for(Some(step));
                Ok(if code { "code" } else { "mailbox" }.into())
            }
            Err(LoginError::HumanVerification(h)) => Ok(h.verification_url()),
            Err(error) => anyhow::bail!("{}", login_failure(&error)),
        }
    }
    async fn finish(&self, login: login::Unlocked) -> Result<String> {
        let stored = StoredSession::capture(
            login.resume_parameters().await,
            login
                .key_passphrases
                .iter()
                .map(|(k, v)| Ok((k.to_owned(), std::str::from_utf8(v)?.to_owned())))
                .collect::<Result<_>>()?,
        );
        self.vault.put(ACCOUNT, &serde_json::to_string(&stored)?)?;
        *self.account.write().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(
            Account::attach(login.session, stored, self.vault.clone()),
        ));
        Ok("done".into())
    }
    pub async fn logout(&self) -> Result<()> {
        self.cancel();
        let account = self
            .account
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(account) = &account {
            account.retire();
        }
        self.vault.forget(ACCOUNT)?;
        if let Some(account) = account {
            let session = account.session.clone();
            let _ = tokio::time::timeout(std::time::Duration::from_secs(8), session.end()).await;
        }
        Ok(())
    }
}
pub fn verification_message(message: &str) -> bool {
    HumanVerification::token_from_message(message).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rejected(code: ResponseCode, http_status: u16) -> LoginError {
        LoginError::Rejected(ProtonApiError {
            code,
            http_status,
            message: "secret".into(),
            details: Some(serde_json::json!({"token":"secret"})),
        })
    }
    #[test]
    fn classifies_api_errors_without_private_fields() {
        for (code, status, expected) in [
            (
                ResponseCode::IncorrectLoginCredentials,
                422,
                "username or password",
            ),
            (ResponseCode::HumanVerificationRequired, 422, "verification"),
            (ResponseCode::Unknown, 429, "Too many"),
            (ResponseCode::InvalidApp, 400, "app version"),
            (ResponseCode::Unknown, 503, "unavailable"),
        ] {
            let text = login_failure(&rejected(code, status));
            assert!(text.contains(expected));
            assert!(!text.contains("secret"));
            assert!(text.contains(&format!("HTTP {status}")));
        }
    }
}
