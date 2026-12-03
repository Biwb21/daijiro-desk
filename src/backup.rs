use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn data_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|h| {
        PathBuf::from(h)
            .join(".local")
            .join("share")
            .join("daijiro-desk")
    })
}

fn auto_backup_dir() -> Option<PathBuf> {
    data_dir().map(|d| d.join("backups"))
}

fn export_backup_dir() -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME")?);
    let docs_pt = home.join("Documentos");
    if docs_pt.is_dir() {
        Some(docs_pt.join("daijiro-backups"))
    } else {
        Some(home.join("Documents").join("daijiro-backups"))
    }
}

fn now_stamp(fmt: &str) -> String {
    Command::new("date")
        .arg(format!("+{fmt}"))
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| String::from("backup"))
}

fn create_tar_gz(dest: &PathBuf) -> Result<(), String> {
    let dir = data_dir().ok_or_else(|| String::from("Pasta de dados não encontrada."))?;
    let _ = fs::create_dir_all(&dir);
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Erro criando pasta: {e}"))?;
    }

    let files = ["save.txt", "projects.txt", "history.csv", "reminders.txt"];
    let existing: Vec<&str> = files
        .iter()
        .copied()
        .filter(|f| dir.join(f).is_file())
        .collect();

    if existing.is_empty() {
        return Err(String::from("Nenhum arquivo de dados para fazer backup ainda."));
    }

    let mut cmd = Command::new("tar");
    cmd.arg("-czf").arg(dest).arg("-C").arg(&dir);
    for f in existing {
        cmd.arg(f);
    }

    let status = cmd
        .status()
        .map_err(|e| format!("Erro ao executar tar: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(String::from("Falha ao criar arquivo .tar.gz."))
    }
}

/// Cria um backup diário automático silencioso e mantém apenas os últimos 7 arquivos.
pub fn run_daily_auto_backup() {
    let Some(bdir) = auto_backup_dir() else {
        return;
    };
    let today = now_stamp("%Y-%m-%d");
    let dest = bdir.join(format!("daijiro-auto-{today}.tar.gz"));
    if !dest.exists() {
        let _ = create_tar_gz(&dest);
    }

    // Limpeza: mantém os 7 backups automáticos mais recentes
    if let Ok(entries) = fs::read_dir(&bdir) {
        let mut files: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("daijiro-auto-") && n.ends_with(".tar.gz"))
            })
            .collect();
        files.sort();
        while files.len() > 7 {
            if let Some(old) = files.first().cloned() {
                let _ = fs::remove_file(old);
                files.remove(0);
            }
        }
    }
}

/// Exporta um backup manual datado para ~/Documentos/daijiro-backups/
pub fn export_manual_backup() -> Result<String, String> {
    let dir = export_backup_dir().ok_or_else(|| String::from("Pasta HOME não encontrada."))?;
    let stamp = now_stamp("%Y-%m-%d_%H%M%S");
    let dest = dir.join(format!("daijiro-backup-{stamp}.tar.gz"));
    create_tar_gz(&dest)?;
    Ok(dest.display().to_string())
}

/// Restaura o backup mais recente encontrado (entre backups manuais e automáticos)
pub fn restore_latest_backup() -> Result<String, String> {
    let dir = data_dir().ok_or_else(|| String::from("Pasta de dados não encontrada."))?;
    let mut candidates: Vec<PathBuf> = Vec::new();

    for folder in [export_backup_dir(), auto_backup_dir()].into_iter().flatten() {
        if let Ok(entries) = fs::read_dir(folder) {
            for e in entries.flatten() {
                let p = e.path();
                if p.extension().and_then(|x| x.to_str()) == Some("gz") {
                    candidates.push(p);
                }
            }
        }
    }

    candidates.sort_by_key(|p| {
        p.metadata()
            .and_then(|m| m.modified())
            .ok()
    });

    let latest = candidates
        .last()
        .ok_or_else(|| String::from("Nenhum backup encontrado para restaurar."))?;

    let status = Command::new("tar")
        .arg("-xzf")
        .arg(latest)
        .arg("-C")
        .arg(&dir)
        .status()
        .map_err(|e| format!("Erro ao extrair backup: {e}"))?;

    if status.success() {
        let name = latest
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("backup");
        Ok(format!("Backup restaurado: {name}"))
    } else {
        Err(String::from("Falha ao restaurar o arquivo de backup."))
    }
}

pub fn count_backups() -> usize {
    let mut count = 0;
    for folder in [export_backup_dir(), auto_backup_dir()].into_iter().flatten() {
        if let Ok(entries) = fs::read_dir(folder) {
            count += entries
                .flatten()
                .filter(|e| e.path().extension().and_then(|x| x.to_str()) == Some("gz"))
                .count();
        }
    }
    count
}
