#[cfg(test)]
#[cfg(all(target_os = "android", not(test)))]
#[path = "tests/device_seams/input/android.rs"]
mod android;

#[path = "tests/input/mod.rs"]
#[cfg(test)]
mod tests;
