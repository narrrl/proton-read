#[cfg(feature = "drive")]
mod drive;
use anyhow::{Context, Result, ensure};
use read_core::{Catalog, Release};
use std::{
    fs::{self, File},
    path::Path,
};
use tiny_http::{Header, Method, Response, Server};
use uuid::Uuid;

fn scan(dir: &Path) -> Result<Catalog> {
    let mut releases = vec![];
    for item in fs::read_dir(dir)? {
        let item = item?;
        let path = item.path();
        if !item.file_type()?.is_file()
            || !path
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("cbz") || x.eq_ignore_ascii_case("zip"))
        {
            continue;
        }
        let Some(file) = item.file_name().to_str().map(str::to_owned) else {
            eprintln!("Skipped non-UTF8 filename");
            continue;
        };
        match File::open(path)
            .map_err(anyhow::Error::from)
            .and_then(|f| Release::inspect(file.clone(), f))
        {
            Ok(r) => releases.push(r),
            Err(e) => eprintln!("Skipped {file:?}: {e}"),
        }
    }
    ensure!(
        !releases.is_empty(),
        "no readable CBZ or ZIP files in this directory"
    );
    Ok(Catalog::build(releases))
}

fn image(
    catalog: &Catalog,
    url: &str,
    load: &mut impl FnMut(&Release, usize) -> Result<Vec<u8>>,
) -> Result<(&'static str, Vec<u8>)> {
    let (release, page) = url.split_once('/').context("bad page")?;
    let r = catalog
        .releases
        .get(release.parse::<usize>()?)
        .context("unknown release")?;
    let bytes = load(r, page.parse()?)?;
    let kind = if bytes.starts_with(b"\xff\xd8\xff") {
        "image/jpeg"
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        "image/png"
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        "image/webp"
    } else {
        anyhow::bail!("unsupported page")
    };
    Ok((kind, bytes))
}

fn serve(
    title: &str,
    catalog: &Catalog,
    private: bool,
    mut load: impl FnMut(&Release, usize) -> Result<Vec<u8>>,
) -> Result<()> {
    let host = "127.0.0.1:8765";
    let server = Server::http(host).map_err(|e| anyhow::anyhow!("{e}"))?;
    let prefix = format!("/{}/", Uuid::new_v4());
    let data = serde_json::to_vec(&serde_json::json!({
        "title":title,"private":private,
        "catalog":catalog
    }))?;
    println!("Open http://{host}{prefix}  (Ctrl+C to stop)");
    for req in server.incoming_requests() {
        let route = req.url().strip_prefix(&prefix);
        let valid = req.method() == &Method::Get
            && req
                .headers()
                .iter()
                .any(|h| h.field.equiv("Host") && h.value.as_str() == host);
        let result = match route.filter(|_| valid) {
            Some("") => Some((
                "text/html; charset=utf-8",
                include_bytes!("reader.html").to_vec(),
            )),
            Some("catalog") => Some(("application/json", data.clone())),
            Some(url) => image(catalog, url, &mut load).ok(),
            None => None,
        };
        let Some((kind, bytes)) = result else {
            let _ = req.respond(Response::empty(404));
            continue;
        };
        let mut response = Response::from_data(bytes);
        for (k, v) in [
            ("Content-Type", kind),
            ("Cache-Control", "no-store"),
            ("X-Content-Type-Options", "nosniff"),
            ("Referrer-Policy", "no-referrer"),
            ("Cross-Origin-Resource-Policy", "same-origin"),
            (
                "Content-Security-Policy",
                "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src 'self'; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'",
            ),
        ] {
            response.add_header(Header::from_bytes(k, v).unwrap());
        }
        let _ = req.respond(response);
    }
    Ok(())
}

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let usage = "usage: read-local <scan|serve> <single-series folder>";
    let action = args.next().context(usage)?;
    #[cfg(feature = "drive")]
    if action == "share" && args.len() == 0 {
        return drive::run();
    }
    let folder = args.next().context(usage)?;
    ensure!(
        (action == "scan" || action == "serve") && args.next().is_none(),
        usage
    );
    let dir = Path::new(&folder).canonicalize()?;
    let catalog = scan(&dir)?;
    if action == "serve" {
        serve(
            &dir.file_name().unwrap_or_default().to_string_lossy(),
            &catalog,
            false,
            |r, page| {
                let path = dir.join(&r.file);
                ensure!(path.symlink_metadata()?.is_file(), "source changed");
                r.read_page(File::open(path)?, page)
            },
        )
    } else {
        serde_json::to_writer(std::io::stdout().lock(), &catalog)?;
        Ok(())
    }
}
