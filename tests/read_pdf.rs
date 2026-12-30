//! `opencircle read-pdf`: the process that reads a PDF for the AI chat.
use std::io::Write;
use std::process::{Command, Stdio};

fn read(pdf: &[u8]) -> (bool, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_opencircle"))
        .arg("read-pdf")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(pdf).unwrap();
    let out = child.wait_with_output().unwrap();
    (out.status.success(), String::from_utf8(out.stdout).unwrap())
}

/// A PDF of the numbered objects `bodies`, the first its catalog.
fn pdf(bodies: &[String]) -> Vec<u8> {
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut at = Vec::new();
    for (i, body) in bodies.iter().enumerate() {
        at.push(out.len());
        out.extend(format!("{} 0 obj\n{body}\nendobj\n", i + 1).bytes());
    }
    let table = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", at.len() + 1).bytes());
    for at in &at {
        out.extend(format!("{at:010} 00000 n \n").bytes());
    }
    let size = at.len() + 1;
    out.extend(
        format!("trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{table}\n%%EOF\n").bytes(),
    );
    out
}

fn stream(head: &str, text: &str) -> String {
    format!(
        "<< {head} /Length {} >>\nstream\n{text}\nendstream",
        text.len()
    )
}

/// Its words come out; one broken or made to go round for ever ends in a failure of that process.
#[test]
fn a_pdfs_words_come_out_and_a_bad_one_only_fails() {
    let page = |content: &str, form: &str| {
        pdf(&[
            "<< /Type /Catalog /Pages 2 0 R >>".into(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".into(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 300] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> /XObject << /X 6 0 R >> >> >>".into(),
            stream("", content),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".into(),
            stream(
                "/Type /XObject /Subtype /Form /BBox [0 0 9 9] /Resources << /XObject << /X 6 0 R >> >>",
                form,
            ),
        ])
    };
    let (ok, text) = read(&page("BT /F1 12 Tf 20 200 Td (Desk lamp) Tj ET", ""));
    assert!(ok && text.contains("Desk lamp"), "{ok} {text:?}");
    assert!(!read(b"%PDF-1.4 broken").0);
    // (a form that draws itself: without its own process this took the app down)
    let start = std::time::Instant::now();
    let _ = read(&page("/X Do", "/X Do"));
    assert!(start.elapsed().as_secs() < 20);
}
