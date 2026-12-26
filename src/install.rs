use anyhow::{ensure, Context, Result};
use std::{env, fs, io, os::windows::process::CommandExt, path::PathBuf, process::Command};
use windows::{
    core::{Interface, HSTRING},
    Win32::{
        System::Com::{CoCreateInstance, CoTaskMemFree, IPersistFile, CLSCTX_INPROC_SERVER},
        UI::Shell::{
            FOLDERID_LocalAppData, FOLDERID_Programs, IShellLinkW, SHGetKnownFolderPath, ShellLink,
            KF_FLAG_DEFAULT,
        },
    },
};
use winreg::{enums::HKEY_CURRENT_USER, RegKey};

const CONFIG: &str = r"Software\PrivacyGuard";
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const REMOVE: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\PrivacyGuard";

fn user() -> RegKey {
    RegKey::predef(HKEY_CURRENT_USER)
}

pub fn config() -> Result<RegKey> {
    Ok(user().create_subkey(CONFIG)?.0)
}

pub fn existing() -> io::Result<RegKey> {
    user().open_subkey(CONFIG)
}

fn folder(id: &windows::core::GUID) -> Result<PathBuf> {
    unsafe {
        let raw = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None)?;
        let value = raw.to_string();
        CoTaskMemFree(Some(raw.as_ptr().cast()));
        Ok(PathBuf::from(value?))
    }
}

pub fn exe() -> Result<PathBuf> {
    Ok(folder(&FOLDERID_LocalAppData)?.join(r"Programs\PrivacyGuard\PrivacyGuard.exe"))
}

fn shortcut() -> Result<PathBuf> {
    Ok(folder(&FOLDERID_Programs)?.join("PrivacyGuard.lnk"))
}

pub fn startup() -> bool {
    user()
        .open_subkey(RUN)
        .and_then(|k| k.get_value::<String, _>("PrivacyGuard"))
        .is_ok()
}

pub fn set_startup(enabled: bool) -> Result<()> {
    let key = user().create_subkey(RUN)?.0;
    if enabled {
        key.set_value(
            "PrivacyGuard",
            &format!("\"{}\" --background", exe()?.display()),
        )?;
    } else {
        missing_ok(key.delete_value("PrivacyGuard"))?;
    }
    Ok(())
}

fn missing_ok(result: io::Result<()>) -> io::Result<()> {
    match result {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

pub fn install() -> Result<()> {
    let target = exe()?;
    deploy(&target, &shortcut()?)?;
    register_removal(&target, &user().create_subkey(REMOVE)?.0)
}

fn deploy(target: &std::path::Path, path: &std::path::Path) -> Result<()> {
    let current = env::current_exe()?;
    fs::create_dir_all(target.parent().unwrap())?;
    if current != target {
        let staged = target.with_extension("new");
        fs::copy(current, &staged)?;
        fs::rename(&staged, target).context("请先从托盘退出正在运行的 PrivacyGuard")?;
    }
    fs::create_dir_all(path.parent().unwrap())?;
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(target.as_os_str()))?;
        let file: IPersistFile = link.cast()?;
        file.Save(&HSTRING::from(path.as_os_str()), true)?;
    }
    Ok(())
}

fn register_removal(target: &std::path::Path, key: &RegKey) -> Result<()> {
    key.set_value("DisplayName", &"PrivacyGuard 窗口隐私保护")?;
    key.set_value("DisplayVersion", &env!("CARGO_PKG_VERSION"))?;
    key.set_value("DisplayIcon", &target.as_os_str())?;
    key.set_value(
        "UninstallString",
        &format!("\"{}\" --uninstall", target.display()),
    )?;
    key.set_value("NoModify", &1u32)?;
    key.set_value("NoRepair", &1u32)?;
    Ok(())
}

#[cfg(test)]
#[test]
fn install_to_isolated_directory() -> Result<()> {
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
    let tx = winreg::transaction::Transaction::new()?;
    let (key, _) = winreg::HKCU.create_subkey_transacted(
        format!(r"Software\PrivacyGuard.DeployTest.{}", std::process::id()),
        &tx,
    )?;
    let base = env::current_dir()?
        .join("target")
        .join(format!("安装测试 {}", std::process::id()));
    fs::create_dir(&base)?;
    let target = base.join("PrivacyGuard.exe");
    let link = base.join("PrivacyGuard.lnk");
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
    }
    let result = deploy(&target, &link);
    unsafe {
        CoUninitialize();
    }
    result?;
    assert_eq!(
        fs::metadata(&target)?.len(),
        fs::metadata(env::current_exe()?)?.len()
    );
    assert!(fs::metadata(&link)?.len() > 0);
    register_removal(&target, &key)?;
    assert_eq!(
        key.get_value::<String, _>("UninstallString")?,
        format!("\"{}\" --uninstall", target.display())
    );
    drop(key);
    tx.rollback()?;
    fs::remove_file(link)?;
    fs::remove_file(target)?;
    fs::remove_dir(base)?;
    Ok(())
}

pub fn uninstall() -> Result<()> {
    let target = exe()?;
    ensure!(env::current_exe()? == target, "请通过 Windows 设置卸载。");
    set_startup(false)?;
    missing_ok(fs::remove_file(shortcut()?))?;
    // Only the installed executable is removed after this process releases its image.
    // Pass the path as data so it is never interpolated into shell code.
    let ps = PathBuf::from(env::var_os("SystemRoot").context("找不到 Windows 目录")?)
        .join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    Command::new(ps).creation_flags(0x08000000)
        .env("PG_FILE", &target).env("PG_PID", std::process::id().to_string())
        .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command",
            "Wait-Process -Id $env:PG_PID -ErrorAction SilentlyContinue; Remove-Item -LiteralPath $env:PG_FILE -Force; try { [IO.Directory]::Delete([IO.Path]::GetDirectoryName($env:PG_FILE)) } catch {}"])
        .spawn()?;
    missing_ok(user().delete_subkey(REMOVE))?;
    missing_ok(user().delete_subkey(CONFIG))?;
    Ok(())
}
