use anyhow::{Context, Result};
use keyring::Entry;

const SERVICE_NAME: &str = "com.local.emailclient";

pub fn save_password(account_id: &str, password: &str) -> Result<()> {
    let entry = Entry::new(SERVICE_NAME, account_id).context("初始化系统凭据条目失败")?;
    entry
        .set_password(password)
        .context("写入 Windows 凭据管理器失败")?;
    Ok(())
}

pub fn get_password(account_id: &str) -> Result<String> {
    let entry = Entry::new(SERVICE_NAME, account_id).context("初始化系统凭据条目失败")?;
    entry
        .get_password()
        .context("从系统凭据管理器读取授权码失败")
}

pub fn delete_password(account_id: &str) -> Result<()> {
    let entry = Entry::new(SERVICE_NAME, account_id).context("初始化系统凭据条目失败")?;
    match entry.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(anyhow::anyhow!("删除系统凭据失败: {e}")),
    }
}
