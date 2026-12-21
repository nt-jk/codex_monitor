//! 내장 자산은 빌드 때 고정합니다. 외부 모드는 지정한 디렉터리 핸들 아래만 다시 엽니다.
use anyhow::{Context, Result, bail, ensure};
use cap_fs_ext::{DirExt, FollowSymlinks, MetadataExt, OpenOptionsFollowExt};
use cap_std::{
    ambient_authority,
    fs::{Dir, OpenOptions},
};
use std::{io::Read, path::Path};

const MAX_BYTES: u64 = 8 * 1024 * 1024;

pub(super) struct Assets(Option<Dir>);

fn reserved(component: &str) -> bool {
    component.eq_ignore_ascii_case("data") || component.eq_ignore_ascii_case("logs")
}

fn valid_part(part: &str) -> bool {
    part.starts_with(|c: char| c.is_ascii_alphanumeric())
        && !part.ends_with('.')
        && !reserved(part)
        && part
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
}

pub(super) fn mime(name: &str) -> Option<&'static str> {
    match name {
        "index.html" => Some("text/html; charset=utf-8"),
        "app.js" => Some("text/javascript; charset=utf-8"),
        "style.css" => Some("text/css; charset=utf-8"),
        _ if name.starts_with("assets/")
            && name.len() <= 256
            && name.split('/').all(valid_part) =>
        {
            match name.rsplit_once('.')?.1 {
                "js" => Some("text/javascript; charset=utf-8"),
                "css" => Some("text/css; charset=utf-8"),
                "woff2" => Some("font/woff2"),
                "png" => Some("image/png"),
                "svg" => Some("image/svg+xml"),
                _ => None,
            }
        }
        _ => None,
    }
}

impl Assets {
    pub fn new(path: Option<&Path>) -> Result<Self> {
        let Some(path) = path else {
            return Ok(Self(None));
        };
        ensure!(!path.as_os_str().is_empty(), "Missing --ui directory");
        // 경로 끝의 구분자가 링크 검사를 우회하지 않게 하고 뷰어 저장 경로는 열지 않습니다.
        let path = path.components().as_path();
        ensure!(
            !path
                .file_name()
                .is_some_and(|s| reserved(&s.to_string_lossy())),
            "Cannot use viewer data or logs as --ui"
        );
        let metadata = path
            .symlink_metadata()
            .context("Cannot access --ui directory")?;
        ensure!(metadata.is_dir(), "--ui must be a directory, not a link");
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            ensure!(
                metadata.file_attributes() & 0x400 == 0,
                "--ui cannot be a reparse point"
            );
        }
        let dir = Dir::open_ambient_dir(path, ambient_authority())
            .context("Cannot open --ui directory")?;
        let assets = Self(Some(dir));
        assets
            .read("index.html")
            .context("Cannot read --ui/index.html")?;
        Ok(assets)
    }

    pub fn read(&self, name: &str) -> Result<Vec<u8>> {
        ensure!(mime(name).is_some(), "Unknown asset");
        let Some(root) = &self.0 else {
            let bytes: &[u8] = match name {
                "index.html" => include_bytes!("../../ui/index.html"),
                "app.js" => include_bytes!("../../ui/app.js"),
                "style.css" => include_bytes!("../../ui/style.css"),
                "assets/theme.css" => include_bytes!("../../ui/assets/theme.css"),
                "assets/view.js" => include_bytes!("../../ui/assets/view.js"),
                "assets/dialogs.js" => include_bytes!("../../ui/assets/dialogs.js"),
                "assets/icons.svg" => include_bytes!("../../ui/assets/icons.svg"),
                "assets/mark.svg" => include_bytes!("../../ui/assets/mark.svg"),
                _ => bail!("Unknown embedded asset"),
            };
            return Ok(bytes.to_vec());
        };
        let mut parts = name.split('/');
        let file_name = parts.next_back().context("Missing filename")?;
        let mut dir = root.try_clone()?;
        for part in parts {
            dir = dir.open_dir_nofollow(part)?;
        }
        ensure!(
            dir.symlink_metadata(file_name)?.is_file(),
            "Expected a regular UI file"
        );
        let file = dir.open_with(
            file_name,
            OpenOptions::new().read(true).follow(FollowSymlinks::No),
        )?;
        let metadata = file.metadata()?;
        ensure!(
            metadata.is_file() && metadata.nlink() == 1,
            "Unsupported UI file or link"
        );
        ensure!(metadata.len() <= MAX_BYTES, "UI file too large");
        let mut data = Vec::new();
        file.take(MAX_BYTES + 1).read_to_end(&mut data)?;
        ensure!(data.len() <= MAX_BYTES as usize, "UI file too large");
        Ok(data)
    }
}
