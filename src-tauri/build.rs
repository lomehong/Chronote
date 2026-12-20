use std::path::{Path, PathBuf};

/// target 目录：从 `OUT_DIR` 反推（`<target>/<profile>/build/<pkg>-<hash>/out` → 上四级），
/// 认共享 target 目录（本机 `~/.cargo/config.toml` 的 `build.target-dir`）与常规 `target/`。
fn target_dir() -> Option<PathBuf> {
    if let Ok(out) = std::env::var("OUT_DIR") {
        if let Some(dir) = Path::new(&out).ancestors().nth(4) {
            if dir.is_dir() {
                return Some(dir.to_path_buf());
            }
        }
    }
    if let Ok(dir) = std::env::var("CARGO_TARGET_DIR") {
        if !dir.trim().is_empty() {
            return Some(PathBuf::from(dir));
        }
    }
    std::env::var("CARGO_MANIFEST_DIR")
        .ok()
        .map(PathBuf::from)
        .and_then(|manifest| manifest.parent().map(|root| root.join("target")))
}

/// 打包要的 rig-harness 助手进程：`tauri.bundle.conf.json` 的 `bundle.resources` 把它装到
/// 安装目录根（与 chronote.exe 同目录）。正式打包由 workflow / 手工步骤先构建并拷贝；
/// 这里尽力从 target 目录补一份，方便本地 `tauri build`；普通编译缺文件不在这里失败。
fn ensure_agent_sidecar() {
    let Ok(manifest) = std::env::var("CARGO_MANIFEST_DIR") else {
        return;
    };
    let dest = PathBuf::from(manifest)
        .join("binaries")
        .join("chronote-agent.exe");
    println!("cargo:rerun-if-changed={}", dest.display());
    if dest.is_file() {
        return;
    }
    let Some(target) = target_dir() else {
        return;
    };
    for profile in ["release", "debug"] {
        let src = target.join(profile).join("chronote-agent.exe");
        if src.is_file() {
            if let Some(dir) = dest.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            if std::fs::copy(&src, &dest).is_ok() {
                println!(
                    "cargo:warning=已从 {} 拷贝 chronote-agent.exe 到 src-tauri/binaries/",
                    src.display()
                );
                return;
            }
        }
    }
    println!(
        "cargo:warning=src-tauri/binaries/chronote-agent.exe 不存在；打安装包前请先构建 chronote-agent"
    );
}

fn main() {
    println!("cargo:rerun-if-changed=icons/icon.ico");
    ensure_agent_sidecar();
    tauri_build::build()
}
