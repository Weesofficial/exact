use display::place::Place;
use windows::{Globalization::Calendar, System::UserProfile::GlobalizationPreferences};
use windows_sys::Win32::{
    Foundation::{FILETIME, SYSTEMTIME},
    System::{
        SystemInformation::GetSystemTimePreciseAsFileTime,
        Time::{FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime},
    },
};

/// 1970 in the 100 ns units since 1601 that a FILETIME counts.
const UNIX: i64 = 116_444_736_000_000_000;

fn ticks(time: FILETIME) -> i64 {
    i64::from(time.dwHighDateTime) << 32 | i64::from(time.dwLowDateTime)
}

/// The date, zone and languages that Windows is set to.
pub fn place<const LOCALIZED: bool>() -> Result<Place, String> {
    let (mut now, mut local) = (FILETIME::default(), FILETIME::default());
    let (mut utc, mut wall) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    // Both of these lose the same part of a millisecond.
    let mut whole = FILETIME::default();
    // SAFETY: each pointer is to a local of the declared type.
    let read = unsafe {
        GetSystemTimePreciseAsFileTime(&mut now);
        FileTimeToSystemTime(&now, &mut utc) != 0
            && SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut wall) != 0
            && SystemTimeToFileTime(&utc, &mut whole) != 0
            && SystemTimeToFileTime(&wall, &mut local) != 0
    };
    if !read {
        return Err("Windows did not tell the local time".into());
    }
    let failed = |e: windows::core::Error| e.to_string();
    let calendar = Calendar::new().map_err(failed)?;
    let languages = GlobalizationPreferences::Languages().map_err(failed)?;
    let format = calendar.ResolvedLanguage().map_err(failed)?;
    let mut preferred_languages = Vec::new();
    if LOCALIZED {
        for i in 0..languages.Size().map_err(failed)? {
            preferred_languages.push(languages.GetAt(i).map_err(failed)?.to_string());
        }
    }
    Ok(Place {
        preferred_languages,
        epoch: (ticks(now) - UNIX) as f64 / 10_000.,
        offset: (ticks(local) - ticks(whole)) as f64 / 600_000_000.,
        zone: calendar.GetTimeZone().map_err(failed)?.to_string(),
        locale: languages.GetAt(0).map_err(failed)?.to_string(),
        format_locale: format.to_string(),
    })
}
