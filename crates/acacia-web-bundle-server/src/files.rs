use std::{
    fs,
    path::{Component, Path, PathBuf},
};

use crate::response::WebBundleResponse;

/// The files of one bundle, under a canonical root.
pub(crate) struct BundleFiles {
    pub(crate) root: PathBuf,
    /// Added to the end of the root `index.html`.
    pub(crate) index_suffix: String,
}

impl BundleFiles {
    /// Answers with the file a request path names.
    pub(crate) fn respond(&self, path: &str) -> WebBundleResponse {
        self.read(path).unwrap_or_else(WebBundleResponse::error)
    }

    fn read(&self, path: &str) -> Result<WebBundleResponse, u16> {
        let file = self.find(path)?;
        let mut body = fs::read(&file).map_err(|_| 404_u16)?;
        if file == self.root.join("index.html") {
            body.extend_from_slice(self.index_suffix.as_bytes());
        }
        Ok(WebBundleResponse {
            status: 200,
            content_type: content_type(&file),
            body,
        })
    }

    /// The file a request path names, or the status that refuses it. The file
    /// keeps its name in the bundle, which its content type comes from, where
    /// that is a symlink to another.
    fn find(&self, path: &str) -> Result<PathBuf, u16> {
        if !path.starts_with('/') {
            return Err(400);
        }
        let path = percent_decode(path)
            .filter(|path| !path.contains(['\0', '\\']))
            .ok_or(400_u16)?;
        let mut file = self.root.clone();
        for component in Path::new(path.trim_start_matches('/')).components() {
            match component {
                Component::Normal(name) => file.push(name),
                Component::CurDir => {}
                Component::ParentDir | Component::RootDir | Component::Prefix(_) => return Err(403),
            }
        }
        if self.resolve(&file)?.is_dir() {
            file.push("index.html");
            self.resolve(&file)?;
        }
        Ok(file)
    }

    /// Where a path of the bundle leads, which must be inside the root.
    fn resolve(&self, path: &Path) -> Result<PathBuf, u16> {
        let resolved = path.canonicalize().map_err(|_| 404_u16)?;
        if resolved.starts_with(&self.root) {
            Ok(resolved)
        } else {
            Err(403)
        }
    }
}

/// The text a percent-encoded `value` stands for, if it is one.
pub(crate) fn percent_decode(value: &str) -> Option<String> {
    let mut decoded = Vec::with_capacity(value.len());
    let mut bytes = value.bytes();
    while let Some(byte) = bytes.next() {
        decoded.push(if byte == b'%' {
            let high = char::from(bytes.next()?).to_digit(16)?;
            let low = char::from(bytes.next()?).to_digit(16)?;
            (high * 16 + low) as u8
        } else {
            byte
        });
    }
    String::from_utf8(decoded).ok()
}

fn content_type(path: &Path) -> &'static str {
    let extension = path.extension().and_then(|extension| extension.to_str());
    match extension.unwrap_or_default().to_ascii_lowercase().as_str() {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "wasm" => "application/wasm",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "ico" => "image/x-icon",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "eot" => "application/vnd.ms-fontobject",
        "wav" => "audio/wav",
        "ogg" => "audio/ogg",
        "opus" => "audio/opus",
        "flac" => "audio/flac",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        _ => "application/octet-stream",
    }
}
