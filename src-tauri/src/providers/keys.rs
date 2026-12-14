use crate::error::{AppError, AppResult};

const SERVICE: &str = "flux-code";

fn entry(provider_id: &str) -> AppResult<keyring::Entry> {
    keyring::Entry::new(SERVICE, provider_id).map_err(|e| {
        AppError::new(
            "credential-vault",
            "Flux could not open the Windows credential vault.",
        )
        .with_detail(e.to_string())
    })
}

pub fn set_key(provider_id: &str, key: &str) -> AppResult<()> {
    entry(provider_id)?.set_password(key).map_err(|e| {
        AppError::new(
            "credential-vault",
            "Flux could not save the key in the Windows credential vault.",
        )
        .with_detail(e.to_string())
    })
}

pub fn get_key(provider_id: &str) -> AppResult<Option<String>> {
    match entry(provider_id)?.get_password() {
        Ok(value) if value.is_empty() => Ok(None),
        Ok(value) => Ok(Some(value)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(err) => Err(AppError::new(
            "credential-vault",
            "Flux could not read the Windows credential vault.",
        )
        .with_detail(err.to_string())),
    }
}

pub fn delete_key(provider_id: &str) -> AppResult<()> {
    match entry(provider_id)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(err) => Err(AppError::new(
            "credential-vault",
            "Flux could not remove the key from the Windows credential vault.",
        )
        .with_detail(err.to_string())),
    }
}
