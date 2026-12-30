#![no_main]

libfuzzer_sys::fuzz_target!(|data: &[u8]| soar_fuzz::desktop_entry(data));
