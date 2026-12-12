const ISSUER: totp::Issuer<'static> = totp::Issuer::new_or_panic("garimpo:admin");

let _ = ISSUER;
