const ISSUER: totp::Issuer<'static> = totp::Issuer::new_or_panic("garimpo");

let _ = ISSUER;
