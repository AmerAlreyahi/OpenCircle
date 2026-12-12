//! Desktop Entry (Linux `.desktop` files) text rules shared by the entries we write.

/// `path` as the Exec program (desktop entry spec): quoted unless every character
/// is plain; inside the quotes `"` `` ` `` `$` `\` take a backslash, then the
/// string's own escaping doubles every backslash. `%` is always doubled.
pub fn exec_quote(path: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "/._-+".contains(c);
    if path.chars().all(plain) {
        return path.to_string();
    }
    let mut out = String::from("\"");
    for c in path.chars() {
        match c {
            '"' | '`' | '$' => {
                out.push_str(r"\\");
                out.push(c);
            }
            '\\' => out.push_str(r"\\\\"),
            '%' => out.push_str("%%"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::exec_quote;

    /// Spaces and specials are quoted per the desktop entry spec.
    #[test]
    fn the_exec_program_is_quoted_as_the_spec_says() {
        assert_eq!(exec_quote("/home/a/oc"), "/home/a/oc");
        assert_eq!(exec_quote("/home/a b/oc"), r#""/home/a b/oc""#);
        assert_eq!(exec_quote("/x/$y%"), r#""/x/\\$y%%""#);
        assert_eq!(exec_quote(r"/x\y"), r#""/x\\\\y""#);
        assert_eq!(
            exec_quote("/Apps 100%/$HOME/`x`/a\\b\"c/OC"),
            r#""/Apps 100%%/\\$HOME/\\`x\\`/a\\\\b\\"c/OC""#
        );
    }
}
