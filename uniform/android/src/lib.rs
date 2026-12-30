//! Draws a scene as the uniform renderer does (LLP 1172.023.007 D16) in tiles that an Android view
//! shows.
#[cfg(target_os = "android")]
mod bitmap;
#[cfg(target_os = "android")]
mod calls;
#[cfg(any(target_os = "android", test))]
mod driver;
#[cfg(any(target_os = "android", test))]
mod fields;
#[cfg(any(target_os = "android", test))]
mod letters;
#[cfg(any(target_os = "android", test))]
mod pace;
#[cfg(target_os = "android")]
mod screen;
#[cfg(target_os = "android")]
mod surface;
#[cfg(target_os = "android")]
mod view;

#[cfg(target_os = "android")]
pub use surface::MANIFEST;
