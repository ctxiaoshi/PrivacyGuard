use anyhow::{bail, ensure, Result};
use std::{
    io,
    ptr::{null, null_mut},
    time::{SystemTime, UNIX_EPOCH},
};
use subtle::ConstantTimeEq;
use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};
use winreg::{enums::REG_BINARY, RegKey, RegValue};
use zeroize::{Zeroize, Zeroizing};

const VALUE: &str = "CredentialV1";
const ROUNDS: u64 = 600_000;

pub fn valid(pin: &[u8]) -> bool {
    (6..=12).contains(&pin.len()) && pin.iter().all(u8::is_ascii_digit)
}

fn derive(pin: &[u8], salt: &[u8]) -> Result<Zeroizing<[u8; 32]>> {
    let mut hash = Zeroizing::new([0; 32]);
    unsafe {
        let mut alg = null_mut();
        ensure!(
            BCryptOpenAlgorithmProvider(
                &mut alg,
                BCRYPT_SHA256_ALGORITHM,
                null(),
                BCRYPT_ALG_HANDLE_HMAC_FLAG
            ) == 0,
            "无法打开 Windows 加密服务"
        );
        let result = BCryptDeriveKeyPBKDF2(
            alg,
            pin.as_ptr(),
            pin.len() as u32,
            salt.as_ptr(),
            salt.len() as u32,
            ROUNDS,
            hash.as_mut_ptr(),
            32,
            0,
        );
        BCryptCloseAlgorithmProvider(alg, 0);
        ensure!(result == 0, "PIN 校验失败，请检查 Windows 加密服务");
    }
    Ok(hash)
}

// DPAPI defaults to the current Windows user. The input buffer is never modified.
fn dpapi(data: &[u8], protect: bool) -> Result<Zeroizing<Vec<u8>>> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: data.len().try_into()?,
        pbData: data.as_ptr().cast_mut(),
    };
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe {
        let ok = if protect {
            CryptProtectData(
                &input,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error().into());
        }
        let buf = std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize);
        let copy = Zeroizing::new(buf.to_vec());
        buf.zeroize();
        LocalFree(out.pbData.cast());
        Ok(copy)
    }
}

// 16-byte salt | 32-byte verifier | failure count | retry time (UTC seconds)
struct Record(Zeroizing<[u8; 57]>);

impl Record {
    fn new(pin: &[u8]) -> Result<Self> {
        ensure!(valid(pin), "请输入 6 至 12 位数字。");
        let mut raw = Zeroizing::new([0; 57]);
        unsafe {
            ensure!(
                BCryptGenRandom(
                    null_mut(),
                    raw.as_mut_ptr(),
                    16,
                    BCRYPT_USE_SYSTEM_PREFERRED_RNG
                ) == 0,
                "无法生成随机盐"
            );
        }
        let hash = derive(pin, &raw[..16])?;
        raw[16..48].copy_from_slice(&*hash);
        Ok(Self(raw))
    }

    fn check(&mut self, pin: &[u8], now: u64) -> Result<bool> {
        let until = u64::from_le_bytes(self.0[49..].try_into()?);
        ensure!(
            now >= until,
            "请在 {} 秒后重试。",
            until.saturating_sub(now)
        );
        let hash = derive(pin, &self.0[..16])?;
        let ok = bool::from(self.0[16..48].ct_eq(&*hash));
        let failures = if ok {
            0
        } else {
            self.0[48].saturating_add(1).min(9)
        };
        self.0[48] = failures;
        let delay = if failures < 5 {
            0
        } else {
            (30u64 << (failures - 5)).min(300)
        };
        self.0[49..].copy_from_slice(&(now + delay).to_le_bytes());
        Ok(ok)
    }

    fn save(&self, key: &RegKey) -> Result<()> {
        key.set_raw_value(
            VALUE,
            &RegValue {
                vtype: REG_BINARY,
                bytes: dpapi(&*self.0, true)?.to_vec().into(),
            },
        )?;
        Ok(())
    }
}

pub fn configured(key: &RegKey) -> Result<bool> {
    match key.get_raw_value(VALUE) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

pub fn set(key: &RegKey, pin: &[u8]) -> Result<()> {
    Record::new(pin)?.save(key)
}

pub fn verify(key: &RegKey, pin: &[u8]) -> Result<()> {
    ensure!(valid(pin), "请输入 6 至 12 位数字。");
    let raw = dpapi(&key.get_raw_value(VALUE)?.bytes, false)?;
    let mut record = Record(Zeroizing::new(
        raw.as_slice()
            .try_into()
            .map_err(|_| anyhow::anyhow!("PIN 数据损坏"))?,
    ));
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let ok = record.check(pin, now)?;
    record.save(key)?;
    if !ok {
        let until = u64::from_le_bytes(record.0[49..].try_into()?);
        if until > now {
            bail!("PIN 错误，请在 {} 秒后重试。", until - now)
        }
        bail!("PIN 不正确，请重新输入。");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn format() {
        assert!(valid(b"001234") && valid(b"123456789012"));
        for input in ["", "12345", "1234567890123", "12345x", "３４５６７８"] {
            assert!(!valid(input.as_bytes()));
        }
    }
    #[test]
    fn verify_and_throttle() -> Result<()> {
        let mut record = Record::new(b"001234")?;
        assert_ne!(record.0[..16], Record::new(b"001234")?.0[..16]);
        for _ in 0..5 {
            assert!(!record.check(b"123456", 100)?);
        }
        assert!(record.check(b"001234", 129).is_err());
        assert!(record.check(b"001234", 130)?);
        assert_eq!(record.0[48], 0);
        Ok(())
    }
    #[test]
    fn protected_round_trip() -> Result<()> {
        let record = Record::new(b"001234")?;
        let sealed = dpapi(&*record.0, true)?;
        assert_ne!(&sealed[..], &record.0[..]);
        assert_eq!(&dpapi(&sealed, false)?[..], &record.0[..]);
        Ok(())
    }

    #[test]
    fn stored_pin_and_rotation() -> Result<()> {
        let tx = winreg::transaction::Transaction::new()?;
        let path = format!(r"Software\PrivacyGuard.Test.{}", std::process::id());
        let (key, _) = winreg::HKCU.create_subkey_transacted(&path, &tx)?;
        assert!(!configured(&key)?);
        set(&key, b"103045")?;
        assert!(configured(&key)?);
        assert!(verify(&key, b"203045").is_err());
        verify(&key, b"103045")?;
        set(&key, b"456789")?;
        assert!(verify(&key, b"103045").is_err());
        verify(&key, b"456789")?;
        drop(key);
        tx.rollback()?;
        Ok(())
    }
}
