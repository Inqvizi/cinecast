use std::{collections::HashMap, path::Path};

use tokio::{process::Child, sync::Mutex};
use tracing::{debug, warn};

/// Suppresses flashing console windows when spawning CLI child processes
/// (ffmpeg, ffprobe, cloudflared) from a Windows GUI subsystem executable.
#[cfg(windows)]
pub fn hide_console(cmd: &mut tokio::process::Command) {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
pub fn hide_console(_cmd: &mut tokio::process::Command) {}

/// Tracks all spawned child processes (ffmpeg, ffprobe, cloudflared) so they can
/// be cleanly terminated on media switch or application shutdown.
#[derive(Default, Clone)]
pub struct ProcessRegistry {
    children: std::sync::Arc<Mutex<HashMap<String, Child>>>,
}

impl ProcessRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn register(&self, key: String, child: Child) {
        let previous = {
            let mut guard = self.children.lock().await;
            guard.insert(key.clone(), child)
        };

        if let Some(mut old) = previous {
            debug!(key = %key, "terminating replaced child process");
            terminate_child(&mut old).await;
        }
    }

    pub async fn kill_by_key(&self, key: &str) {
        let child = {
            let mut guard = self.children.lock().await;
            guard.remove(key)
        };

        if let Some(mut child) = child {
            debug!(key = %key, "terminating child process");
            terminate_child(&mut child).await;
        }
    }

    pub async fn kill_all(&self) {
        let children: Vec<(String, Child)> = {
            let mut guard = self.children.lock().await;
            guard.drain().collect()
        };

        for (key, mut child) in children {
            debug!(key = %key, "terminating tracked child process on shutdown");
            terminate_child(&mut child).await;
        }
    }

    pub fn cleanup_temp_dir(path: &Path) {
        if !path.exists() {
            return;
        }
        if let Err(err) = std::fs::remove_dir_all(path) {
            warn!(path = %path.display(), error = %err, "failed to remove temporary directory");
        } else {
            debug!(path = %path.display(), "removed temporary directory");
        }
    }
}

async fn terminate_child(child: &mut Child) {
    if let Err(err) = child.kill().await {
        warn!(error = %err, "failed to kill child process (may have already exited)");
    }
    let _ = child.wait().await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn cleanup_temp_dir_removes_nested_files() {
        let base = std::env::temp_dir().join(format!("cinecast-test-{}", Uuid::new_v4().simple()));
        let nested = base.join("hls");
        std::fs::create_dir_all(&nested).expect("create temp dirs");
        std::fs::write(nested.join("seg_000.ts"), b"test").expect("write temp file");

        assert!(base.exists());
        ProcessRegistry::cleanup_temp_dir(&base);
        assert!(!base.exists());

        // Calling on non-existent directory should be a no-op.
        ProcessRegistry::cleanup_temp_dir(&base);
    }
}
