use super::Cloud;
use anyhow::{Context, Result, ensure};
use proton_base_rs::rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const QUERY: &str = r#"query ($q: String!) { Page(perPage: 6) { media(type: MANGA,search: $q) {
 id title { english romaji } startDate { year } volumes chapters genres description(asHtml:false)
 staff(perPage:3) {nodes {name {full}}} coverImage {large}
} } }"#;
#[derive(Serialize, Deserialize, Clone)]
pub struct Match {
    pub id: u64,
    pub title: String,
    pub info: String,
    pub image: String,
}
fn parse(body: &Value) -> Result<Vec<Match>> {
    let rows = body["data"]["Page"]["media"]
        .as_array()
        .context("AniList returned no results")?;
    let tags = regex::Regex::new("<[^>]+>")?;
    Ok(rows
        .iter()
        .filter_map(|r| {
            let title = r["title"]["english"]
                .as_str()
                .or_else(|| r["title"]["romaji"].as_str())?
                .to_owned();
            let mut parts = vec![];
            if let Some(y) = r["startDate"]["year"].as_u64() {
                parts.push(y.to_string())
            }
            for key in ["volumes", "chapters"] {
                if let Some(n) = r[key].as_u64() {
                    parts.push(format!("{n} {key}"))
                }
            }
            for staff in r["staff"]["nodes"].as_array().into_iter().flatten() {
                if let Some(name) = staff["name"]["full"].as_str() {
                    parts.push(name.to_owned())
                }
            }
            for genre in r["genres"].as_array().into_iter().flatten().take(4) {
                if let Some(name) = genre.as_str() {
                    parts.push(name.to_owned())
                }
            }
            let desc = tags.replace_all(r["description"].as_str().unwrap_or_default(), "");
            Some(Match {
                id: r["id"].as_u64()?,
                title,
                info: format!(
                    "{}\n{}",
                    parts.join(" · "),
                    desc.chars().take(1100).collect::<String>()
                ),
                image: r["coverImage"]["large"].as_str().unwrap_or_default().into(),
            })
        })
        .collect())
}
fn client() -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(18))
        .build()?)
}
impl Cloud {
    pub fn search(&self, query: &str) -> Result<Vec<Match>> {
        ensure!(
            !query.trim().is_empty() && query.len() <= 300,
            "Enter a title to search"
        );
        self.rt
            .block_on(async {
                let body = client()?
                    .post("https://graphql.anilist.co")
                    .json(&json!({"query":QUERY,"variables":{"q":query.trim()}}))
                    .send()
                    .await?
                    .error_for_status()?
                    .json::<Value>()
                    .await?;
                parse(&body)
            })
            .context("AniList search failed. Try again later.")
    }
    pub fn matching(&self, key: &str) -> Result<Option<Match>> {
        let data: Option<Vec<u8>> = self
            .db()
            .query_row("SELECT data FROM matches WHERE id=?1", [key], |r| r.get(0))
            .optional()?;
        Ok(data.map(|d| serde_json::from_slice(&d)).transpose()?)
    }
    pub fn choose(&self, key: &str, selection: Option<Match>) -> Result<()> {
        if let Some(m) = selection {
            self.db().execute(
                "INSERT OR REPLACE INTO matches VALUES(?1,?2)",
                params![key, serde_json::to_vec(&m)?],
            )?;
        } else {
            self.db()
                .execute("DELETE FROM matches WHERE id=?1", [key])?;
        }
        Ok(())
    }
    pub fn artwork(&self, key: &str) -> Result<Vec<u8>> {
        let known: Option<Vec<u8>> = self
            .db()
            .query_row("SELECT bytes FROM artwork WHERE id=?1", [key], |r| r.get(0))
            .optional()?;
        if let Some(bytes) = known {
            return Ok(bytes);
        }
        let Some(m) = self.matching(key)? else {
            return Ok(vec![]);
        };
        if !m.image.starts_with("https://s4.anilist.co/file/")
            && !m.image.starts_with("https://s.anilist.co/file/")
        {
            return Ok(vec![]);
        }
        let bytes = self.rt.block_on(async {
            let mut response = client()?.get(m.image).send().await?.error_for_status()?;
            let mut bytes = vec![];
            while let Some(chunk) = response.chunk().await? {
                ensure!(bytes.len() + chunk.len() <= 4_194_304, "Cover too large");
                bytes.extend_from_slice(&chunk);
            }
            Ok::<_, anyhow::Error>(bytes)
        })?;
        self.db().execute(
            "INSERT OR REPLACE INTO artwork VALUES(?1,?2)",
            params![key, bytes],
        )?;
        Ok(bytes)
    }
}
#[test]
fn metadata_handles_missing_english_and_null_counts() {
    let list=parse(&json!({"data":{"Page":{"media":[{"id":7,"title":{"romaji":"Harbor"},"description":"A <b>story</b>","volumes":3}]}}})).unwrap();
    assert_eq!(list[0].title, "Harbor");
    assert_eq!(list[0].info, "3 volumes\nA story");
}
