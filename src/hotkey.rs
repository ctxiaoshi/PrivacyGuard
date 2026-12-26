use anyhow::{ensure, Result};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{Controls::*, Input::KeyboardAndMouse::*},
};
use winreg::RegKey;

pub const LOCK: i32 = 10;
pub const UNLOCK: i32 = 11;

// Same packing as the native hotkey control (modifier byte, virtual key byte).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Keys(pub u16, pub u16);

impl Default for Keys {
    fn default() -> Self {
        Self(0x045a, 0x0458)
    }
}

fn parts(code: u16) -> Result<(u32, u32)> {
    let vk = code as u8;
    let flags = (code >> 8) as u32;
    ensure!(
        vk.is_ascii_uppercase() || vk.is_ascii_digit() || (0x70..=0x7a).contains(&vk),
        "快捷键请使用字母、数字或 F1 至 F11。"
    );
    ensure!(
        flags & (HOTKEYF_CONTROL | HOTKEYF_ALT) != 0,
        "请同时按住 Ctrl 或 Alt。"
    );
    let mut mods = MOD_NOREPEAT;
    for (flag, modifier) in [
        (HOTKEYF_CONTROL, MOD_CONTROL),
        (HOTKEYF_SHIFT, MOD_SHIFT),
        (HOTKEYF_ALT, MOD_ALT),
    ] {
        if flags & flag != 0 {
            mods |= modifier;
        }
    }
    Ok((mods, vk.into()))
}

impl Keys {
    pub fn load(key: &RegKey) -> Self {
        if let Ok(x) = key.get_value::<u32, _>("KeysV2") {
            return Self(x as u16, (x >> 16) as u16);
        }
        match key.get_value::<u32, _>("Keys") {
            Ok(0x0358_035a) | Err(_) => Self::default(),
            Ok(x) => Self(x as u16, (x >> 16) as u16),
        }
    }

    pub fn save(self, key: &RegKey) -> Result<()> {
        key.set_value("KeysV2", &(self.0 as u32 | ((self.1 as u32) << 16)))?;
        Ok(())
    }

    pub unsafe fn register(self, hwnd: HWND) -> Result<()> {
        let a = parts(self.0)?;
        let b = parts(self.1)?;
        ensure!(a != b, "锁定和解锁不能用同一组快捷键。");
        ensure!(
            RegisterHotKey(hwnd, LOCK, a.0, a.1) != 0,
            "锁定快捷键已被占用，请更换。"
        );
        if RegisterHotKey(hwnd, UNLOCK, b.0, b.1) == 0 {
            UnregisterHotKey(hwnd, LOCK);
            anyhow::bail!("解锁快捷键已被占用，请更换。");
        }
        Ok(())
    }
}

pub unsafe fn release(hwnd: HWND) {
    UnregisterHotKey(hwnd, LOCK);
    UnregisterHotKey(hwnd, UNLOCK);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn migrate_only_old_default_keys() -> Result<()> {
        let tx = winreg::transaction::Transaction::new()?;
        let path = format!(r"Software\PrivacyGuard.HotkeyTest.{}", std::process::id());
        let (key, _) = winreg::HKCU.create_subkey_transacted(&path, &tx)?;
        key.set_value("Keys", &0x0358_035au32)?;
        assert_eq!(Keys::load(&key), Keys::default());
        key.set_value("Keys", &0x0457_0451u32)?;
        assert_eq!(Keys::load(&key), Keys(0x0451, 0x0457));
        let custom = Keys(0x035a, 0x0358);
        custom.save(&key)?;
        assert_eq!(Keys::load(&key), custom);
        drop(key);
        tx.rollback()?;
        Ok(())
    }
    #[test]
    fn left_hand_keys() {
        let keys = Keys::default();
        let mods = MOD_NOREPEAT | MOD_ALT;
        assert_eq!(parts(keys.0).unwrap(), (mods, 90));
        assert_eq!(parts(keys.1).unwrap(), (mods, 88));
        assert!(parts(0x015a).is_err());
        assert!(parts(0).is_err());
    }

    #[test]
    fn conflict_releases_first_binding() {
        use std::ptr::null_mut;
        unsafe {
            let hwnd = null_mut();
            let keys = Keys(0x0779, 0x077a);
            let (mods, key) = parts(keys.1).unwrap();
            assert_ne!(RegisterHotKey(hwnd, 99, mods, key), 0);
            assert!(keys.register(hwnd).is_err());
            UnregisterHotKey(hwnd, 99);
            keys.register(hwnd).unwrap();
            release(hwnd);
        }
    }
}
