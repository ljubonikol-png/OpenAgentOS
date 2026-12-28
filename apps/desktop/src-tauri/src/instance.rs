use std::{
    fs::{self, File, OpenOptions},
    path::Path,
};

fn acquire_at(path: &Path) -> Result<File, String> {
    fs::create_dir_all(path.parent().ok_or("Invalid instance lock path")?)
        .map_err(|error| error.to_string())?;
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)
        .map_err(|error| error.to_string())?;
    file.try_lock()
        .map_err(|error| format!("Application instance lock unavailable: {error}"))?;
    Ok(file)
}

pub fn acquire() -> Result<File, String> {
    let root = std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA is unavailable")?;
    acquire_at(&Path::new(&root).join("OpenAgentOS").join("instance.lock"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use openagent_core::TaskId;

    #[test]
    fn only_one_handle_can_hold_the_lock() {
        let path =
            std::env::temp_dir().join(format!("openagent-instance-{}.lock", TaskId::new().0));
        let first = acquire_at(&path).unwrap();
        assert!(acquire_at(&path).is_err());
        drop(first);
        drop(acquire_at(&path).unwrap());
        fs::remove_file(path).unwrap();
    }
}
