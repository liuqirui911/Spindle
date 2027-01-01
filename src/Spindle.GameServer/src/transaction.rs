use crate::config::clear_readonly;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const WORK_DIR_NAME: &str = ".spindle-server-switch";
const JOURNAL_NAME: &str = "journal.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum UndoAction {
    RemoveCreated { path: PathBuf },
    RestoreBackup { target: PathBuf, backup: PathBuf },
    RenameBack { from: PathBuf, to: PathBuf },
}

pub fn work_root(game_dir: &Path) -> PathBuf {
    game_dir.join(WORK_DIR_NAME)
}

fn journal_path(work_dir: &Path) -> PathBuf {
    work_dir.join(JOURNAL_NAME)
}

pub fn has_pending_recovery(game_dir: &Path) -> bool {
    journal_path(&work_root(game_dir)).is_file()
}

fn write_journal(work_dir: &Path, actions: &[UndoAction]) -> Result<(), String> {
    let path = journal_path(work_dir);
    let bytes =
        serde_json::to_vec_pretty(actions).map_err(|e| format!("序列化事务日志失败：{e}"))?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, bytes).map_err(|e| format!("写入事务日志失败：{e}"))?;
    if path.exists() {
        let _ = fs::remove_file(&path);
    }
    fs::rename(&tmp, &path).map_err(|e| format!("提交事务日志失败：{e}"))
}

fn undo_all(actions: &[UndoAction]) -> Vec<String> {
    let mut errors = Vec::new();
    for action in actions.iter().rev() {
        let result = match action {
            UndoAction::RemoveCreated { path } => {
                if path.exists() {
                    clear_readonly(path);
                    if path.is_dir() {
                        fs::remove_dir_all(path)
                            .map_err(|e| format!("删除新建目录 {} 失败：{e}", path.display()))
                    } else {
                        fs::remove_file(path)
                            .map_err(|e| format!("删除新建文件 {} 失败：{e}", path.display()))
                    }
                } else {
                    Ok(())
                }
            }
            UndoAction::RestoreBackup { target, backup } => {
                if backup.exists() {
                    if target.exists() {
                        clear_readonly(target);
                        let remove = if target.is_dir() {
                            fs::remove_dir_all(target)
                        } else {
                            fs::remove_file(target)
                        };
                        if let Err(e) = remove {
                            errors.push(format!("回滚清理 {} 失败：{e}", target.display()));
                            continue;
                        }
                    }
                    if let Some(parent) = target.parent() {
                        if let Err(e) = fs::create_dir_all(parent) {
                            errors.push(format!("回滚创建目录 {} 失败：{e}", parent.display()));
                            continue;
                        }
                    }
                    if let Err(e) = fs::rename(backup, target) {
                        errors.push(format!("回滚恢复 {} 失败：{e}", target.display()));
                    }
                }
                Ok(())
            }
            UndoAction::RenameBack { from, to } => {
                if from.exists() {
                    if to.exists() {
                        errors.push(format!(
                            "回滚目录时目标已存在：{}（尝试从 {} 恢复）",
                            to.display(),
                            from.display()
                        ));
                        continue;
                    }
                    if let Err(e) = fs::rename(from, to) {
                        errors.push(format!("回滚目录 {} 失败：{e}", from.display()));
                    }
                }
                Ok(())
            }
        };
        if let Err(e) = result {
            errors.push(e);
        }
    }
    errors
}

pub fn recover_pending(game_dir: &Path) -> Result<bool, String> {
    let root = work_root(game_dir);
    if !root.exists() {
        return Ok(false);
    }
    let journal = journal_path(&root);
    if journal.is_file() {
        let bytes = fs::read(&journal).map_err(|e| format!("读取事务日志失败：{e}"))?;
        let actions: Vec<UndoAction> =
            serde_json::from_slice(&bytes).map_err(|e| format!("解析事务日志失败：{e}"))?;
        let errors = undo_all(&actions);
        if !errors.is_empty() {
            return Err(format!("上次切换回滚未完整完成：{}", errors.join("；")));
        }
    }
    fs::remove_dir_all(&root).map_err(|e| format!("清理切换工作目录失败：{e}"))?;
    Ok(true)
}

/// Removes stale staging data and creates a fresh work directory.
pub fn prepare_work_dir(game_dir: &Path) -> Result<PathBuf, String> {
    let root = work_root(game_dir);
    if root.exists() {
        if journal_path(&root).is_file() {
            return Err("检测到未完成的事务，请先恢复后再切换".to_string());
        }
        fs::remove_dir_all(&root).map_err(|e| format!("清理旧暂存目录失败：{e}"))?;
    }
    for sub in ["stage", "sdk", "backup"] {
        fs::create_dir_all(root.join(sub)).map_err(|e| format!("创建切换暂存目录失败：{e}"))?;
    }
    Ok(root)
}

pub struct Transaction {
    work_dir: PathBuf,
    actions: Vec<UndoAction>,
    backup_seq: usize,
    committed: bool,
}

impl Transaction {
    pub fn open(game_dir: &Path, work_dir: PathBuf) -> Result<Self, String> {
        if journal_path(&work_dir).exists() {
            return Err("事务日志已存在".to_string());
        }
        fs::create_dir_all(work_dir.join("backup"))
            .map_err(|e| format!("创建备份目录失败：{e}"))?;
        let _ = game_dir;
        Ok(Self {
            work_dir,
            actions: Vec::new(),
            backup_seq: 0,
            committed: false,
        })
    }

    fn flush(&self) -> Result<(), String> {
        write_journal(&self.work_dir, &self.actions)
    }

    fn next_backup(&mut self) -> PathBuf {
        self.backup_seq += 1;
        self.work_dir
            .join("backup")
            .join(format!("{:05}", self.backup_seq))
    }

    fn push(&mut self, action: UndoAction) -> Result<(), String> {
        self.actions.push(action);
        self.flush()
    }

    pub fn rename_dir(&mut self, from: &Path, to: &Path) -> Result<(), String> {
        if !from.is_dir() {
            return Err(format!("源目录不存在：{}", from.display()));
        }
        if to.exists() {
            return Err(format!("目标目录已存在，拒绝覆盖：{}", to.display()));
        }
        self.push(UndoAction::RenameBack {
            from: to.to_path_buf(),
            to: from.to_path_buf(),
        })?;
        if let Err(e) = fs::rename(from, to) {
            self.actions.pop();
            let _ = self.flush();
            return Err(format!("重命名数据目录失败：{e}"));
        }
        Ok(())
    }

    /// Move an existing file to the backup directory. Returns false if the file did not exist.
    pub fn remove_file(&mut self, target: &Path) -> Result<bool, String> {
        if !target.exists() {
            return Ok(false);
        }
        if target.is_dir() {
            return Err(format!("期望文件但发现目录：{}", target.display()));
        }
        let backup = self.next_backup();
        self.push(UndoAction::RestoreBackup {
            target: target.to_path_buf(),
            backup: backup.clone(),
        })?;
        clear_readonly(target);
        if let Err(e) = fs::rename(target, &backup) {
            self.actions.pop();
            let _ = self.flush();
            return Err(format!("备份文件 {} 失败：{e}", target.display()));
        }
        Ok(true)
    }

    pub fn install_file(&mut self, staged: &Path, target: &Path) -> Result<(), String> {
        if !staged.is_file() {
            return Err(format!("暂存文件不存在：{}", staged.display()));
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("创建目标目录失败：{e}"))?;
        }
        if target.exists() {
            if target.is_dir() {
                return Err(format!("目标位置是目录：{}", target.display()));
            }
            let backup = self.next_backup();
            self.push(UndoAction::RestoreBackup {
                target: target.to_path_buf(),
                backup: backup.clone(),
            })?;
            clear_readonly(target);
            if let Err(e) = fs::rename(target, &backup) {
                self.actions.pop();
                let _ = self.flush();
                return Err(format!("备份旧文件 {} 失败：{e}", target.display()));
            }
        }
        self.push(UndoAction::RemoveCreated {
            path: target.to_path_buf(),
        })?;
        if let Err(e) = fs::rename(staged, target) {
            return Err(format!("安装文件 {} 失败：{e}", target.display()));
        }
        Ok(())
    }

    pub fn commit(mut self) -> Result<(), String> {
        self.committed = true;
        let journal = journal_path(&self.work_dir);
        if journal.exists() {
            fs::remove_file(&journal).map_err(|e| format!("清除事务日志失败：{e}"))?;
        }
        if self.work_dir.exists() {
            let _ = fs::remove_dir_all(&self.work_dir);
        }
        Ok(())
    }

    pub fn rollback(self) -> Result<(), String> {
        let errors = undo_all(&self.actions);
        if !errors.is_empty() {
            return Err(format!("回滚未完整完成：{}", errors.join("；")));
        }
        fs::remove_dir_all(&self.work_dir).map_err(|e| format!("清理回滚工作目录失败：{e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rollback_restores_backups_and_directory_rename() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let data = root.join("YuanShen_Data");
        fs::create_dir_all(&data).unwrap();
        fs::write(data.join("a.bin"), b"old-data").unwrap();
        fs::write(root.join("config.ini"), b"old-config").unwrap();

        let work = prepare_work_dir(root).unwrap();
        fs::write(work.join("stage/config.ini"), b"new-config").unwrap();
        fs::write(work.join("stage/exe.bin"), b"new-exe").unwrap();
        let mut tx = Transaction::open(root, work.clone()).unwrap();
        tx.rename_dir(&data, &root.join("GenshinImpact_Data"))
            .unwrap();
        tx.install_file(&work.join("stage/config.ini"), &root.join("config.ini"))
            .unwrap();
        tx.install_file(&work.join("stage/exe.bin"), &root.join("GenshinImpact.exe"))
            .unwrap();
        assert!(root.join("GenshinImpact_Data/a.bin").is_file());
        assert_eq!(fs::read(root.join("config.ini")).unwrap(), b"new-config");

        tx.rollback().unwrap();
        assert!(root.join("YuanShen_Data/a.bin").is_file());
        assert!(!root.join("GenshinImpact_Data").exists());
        assert_eq!(fs::read(root.join("config.ini")).unwrap(), b"old-config");
        assert!(!root.join("GenshinImpact.exe").exists());
        assert!(!work.exists());
    }

    #[test]
    fn crash_recovery_uses_journal() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join("a.bin"), b"old").unwrap();
        fs::write(root.join("stage.bin"), b"new").unwrap();
        let work = prepare_work_dir(root).unwrap();
        let mut tx = Transaction::open(root, work.clone()).unwrap();
        tx.install_file(&root.join("stage.bin"), &root.join("a.bin"))
            .unwrap();
        // Simulate a crash by dropping without commit/rollback.
        std::mem::forget(tx);
        assert!(has_pending_recovery(root));
        assert!(recover_pending(root).unwrap());
        assert_eq!(fs::read(root.join("a.bin")).unwrap(), b"old");
        assert!(!work.exists());
    }
}
