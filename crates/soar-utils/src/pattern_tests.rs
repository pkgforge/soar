use super::*;

#[test]
fn test_apply_sig_variants() {
    let patterns = vec!["foo", "!bar", "baz"]
        .into_iter()
        .map(String::from)
        .collect();
    let sig_variants = apply_sig_variants(patterns);

    assert_eq!(
        sig_variants,
        vec!["{foo,foo.sig}", "!{bar,bar.sig}", "{baz,baz.sig}"]
    );
}
