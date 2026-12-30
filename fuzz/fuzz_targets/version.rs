#![no_main]

libfuzzer_sys::fuzz_target!(|data: &[u8]| soar_fuzz::version(data));
