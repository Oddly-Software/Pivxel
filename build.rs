fn main() {
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=assets/pivxel.ico");
        println!("cargo:rerun-if-changed=assets/pivxel-winter.ico");
        // PIVXEL_ICON=regular or PIVXEL_ICON=winter overrides the date.
        println!("cargo:rerun-if-env-changed=PIVXEL_ICON");
        let winter = match std::env::var("PIVXEL_ICON").as_deref() {
            Ok("winter") => true,
            Ok("regular") => false,
            _ => is_winter_season_now(),
        };
        let icon = if winter { "assets/pivxel-winter.ico" } else { "assets/pivxel.ico" };
        let mut res = winresource::WindowsResource::new();
        res.set_icon(icon);
        if let Err(e) = res.compile() {
            println!("cargo:warning=could not embed the exe icon: {}", e);
        }
    }
}

/// Same window as `canvas::icon::is_winter_season`: December 1 to January 6 (UTC).
#[cfg(windows)]
fn is_winter_season_now() -> bool {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    // Howard Hinnant's days-to-civil, month and day only.
    let z = (secs / 86_400) as i64 + 719_468;
    let doe = z - z.div_euclid(146_097) * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    month == 12 || (month == 1 && day <= 6)
}
