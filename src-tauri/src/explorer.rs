use std::path::Path;

#[tauri::command]
pub fn open_folder(path: String) -> Result<(), String> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err("Folder path is empty".to_string());
    }
    let normalized = trimmed.replace('/', "\\");
    let target = Path::new(&normalized);
    if !target.exists() {
        std::fs::create_dir_all(target)
            .map_err(|e| format!("Directory does not exist and could not be created: {e}"))?;
    }

    #[cfg(windows)]
    {
        std::process::Command::new("explorer.exe")
            .arg(&normalized)
            .spawn()
            .map_err(|e| format!("Failed to open Explorer: {e}"))?;
        return Ok(());
    }

    #[cfg(not(windows))]
    {
        let _ = target;
        Err("open_folder is only supported on Windows".to_string())
    }
}

#[tauri::command]
pub fn open_url(url: String) -> Result<(), String> {
    let trimmed = url.trim();
    if !(trimmed.starts_with("http://") || trimmed.starts_with("https://")) {
        return Err("Only http:// and https:// URLs can be opened".to_string());
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("rundll32.exe")
            .args(["url.dll,FileProtocolHandler", trimmed])
            .creation_flags(crate::settings::CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("Failed opening URL: {e}"))?;
        return Ok(());
    }
    #[cfg(not(windows))]
    {
        let _ = trimmed;
        Err("open_url is only supported on Windows".to_string())
    }
}
