//! The two PDF files of the demo, written here so that the package needs no extra file.

/// A file of the demo.
#[derive(Clone, Debug)]
pub struct GeneratedPdf {
    pub filename: String,
    pub bytes: Vec<u8>,
}

struct Page {
    title: &'static str,
    subtitle: &'static str,
    /// Values with their labels, on cards below the title.
    facts: &'static [(&'static str, &'static str)],
    sections: &'static [(&'static str, &'static [&'static str])],
}

/// The plan for a release, two pages.
pub fn release_plan() -> GeneratedPdf {
    let pages = [
        Page {
            title: "Release plan",
            subtitle: "What ships, who looks after it, and when",
            facts: &[("Third", "Revision"), ("2 weeks", "From freeze to release"), ("4", "Owners")],
            sections: &[
                (
                    "What is in it",
                    &[
                        "The new chat wallpapers, chosen by a vote of the team.",
                        "Faster first frame: the pipelines are compiled when the application is built.",
                        "A scroll position that stays where it was when the window changes its size.",
                    ],
                ),
                (
                    "Order of work",
                    &[
                        "1. Freeze the branch. Only fixes are merged from that day.",
                        "2. Measure the start on the small laptop and on the phone.",
                        "3. Update the site and the release notes.",
                        "4. Tag the release, then publish the packages.",
                    ],
                ),
                (
                    "What can wait",
                    &[
                        "The calendar for the history and the shortcuts for folders move to the next",
                        "version. Both need more design work and nothing depends on them.",
                    ],
                ),
            ],
        },
        Page {
            title: "Checks before the tag",
            subtitle: "The release waits until each of these is done",
            facts: &[("Ines", "Site and notes"), ("Noah", "Measurements"), ("Maya", "Branch and tag")],
            sections: &[
                (
                    "Quality",
                    &[
                        "Every test is green on all platforms.",
                        "The scroll test passes fifty times in a row.",
                        "Nobody has an open question in the team chat.",
                    ],
                ),
                (
                    "Documents",
                    &[
                        "The notes name each change in one sentence, the most useful one first.",
                        "The pictures on the site show the version that ships.",
                    ],
                ),
            ],
        },
    ];
    document("Release_Plan.pdf", "Release plan", (0.11, 0.44, 0.76), &pages)
}

/// Notes about the look of the application, two pages.
pub fn design_notes() -> GeneratedPdf {
    let pages = [
        Page {
            title: "Design notes",
            subtitle: "How the chats should look and feel",
            facts: &[("Inter", "Typeface"), ("4 / 8 / 16", "Spacing"), ("4.5 : 1", "Lowest text contrast")],
            sections: &[
                (
                    "Messages first",
                    &[
                        "The messages are the brightest thing on the screen. Panels and headers stay",
                        "quiet, and a line of text is never longer than is comfortable to read.",
                    ],
                ),
                (
                    "Panels",
                    &[
                        "The chats are on the left, the details are on the right. Each panel is pinned,",
                        "collapsed to a strip, or hidden. It remembers its width and its state.",
                    ],
                ),
                (
                    "Color",
                    &[
                        "One accent color marks what can be pressed and what is selected. Red is only",
                        "for actions that cannot be undone. Color is never the only sign of a state.",
                    ],
                ),
            ],
        },
        Page {
            title: "Small screens",
            subtitle: "The same application on a phone",
            facts: &[("1 page", "At a time"), ("44 px", "Smallest target"), ("720 px", "Two columns from")],
            sections: &[
                (
                    "One thing at a time",
                    &[
                        "The list, the chat and the details are pages that follow each other. The button",
                        "at the top left always leads back.",
                    ],
                ),
                (
                    "Motion",
                    &[
                        "A page comes in within a fifth of a second. Nothing moves without a reason, and",
                        "nothing that is being read ever jumps.",
                    ],
                ),
            ],
        },
    ];
    document("Design_Notes.pdf", "Design notes", (0.44, 0.33, 0.78), &pages)
}

/// The text of a PDF string.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(c, '\\' | '(' | ')') {
            out.push('\\');
        }
        out.push(if c.is_ascii() { c } else { ' ' });
    }
    out
}

fn content(page: &Page, number: usize, count: usize, (r, g, b): (f32, f32, f32)) -> String {
    let mut s = String::new();
    let mut put = |line: String| {
        s.push_str(&line);
        s.push('\n');
    };
    let accent = format!("{r:.3} {g:.3} {b:.3} rg");
    put("1 1 1 rg 0 0 612 792 re f".into());
    put(format!("{accent} 42 738 36 4 re f"));
    put("0.09 0.12 0.16 rg".into());
    put(format!("BT /F2 26 Tf 42 702 Td ({}) Tj ET", escape(page.title)));
    put("0.38 0.44 0.52 rg".into());
    put(format!("BT /F1 12 Tf 42 680 Td ({}) Tj ET", escape(page.subtitle)));

    let gap = 12.0;
    let wide = (528.0 - gap * (page.facts.len() as f32 - 1.0)) / page.facts.len() as f32;
    for (at, (value, label)) in page.facts.iter().enumerate() {
        let x = 42.0 + at as f32 * (wide + gap);
        put(format!("0.95 0.965 0.98 rg {x:.1} 598 {wide:.1} 58 re f"));
        put(format!("{accent} BT /F2 16 Tf {:.1} 629 Td ({}) Tj ET", x + 14.0, escape(value)));
        put(format!("0.38 0.44 0.52 rg BT /F1 9 Tf {:.1} 611 Td ({}) Tj ET", x + 14.0, escape(label)));
    }

    let mut y = 560.0;
    for (title, lines) in page.sections {
        put(format!("0.09 0.12 0.16 rg BT /F2 14 Tf 42 {y:.1} Td ({}) Tj ET", escape(title)));
        y -= 22.0;
        for line in *lines {
            put(format!("0.20 0.24 0.30 rg BT /F1 11 Tf 42 {y:.1} Td ({}) Tj ET", escape(line)));
            y -= 17.0;
        }
        y -= 18.0;
    }
    put("0.87 0.90 0.93 RG 0.6 w 42 52 m 570 52 l S".into());
    put(format!("0.45 0.50 0.57 rg BT /F1 9 Tf 42 36 Td (Page {number} of {count}) Tj ET"));
    s
}

/// A PDF 1.4 file with the standard fonts, one content stream for each page, and an outline.
fn document(filename: &str, title: &str, accent: (f32, f32, f32), pages: &[Page]) -> GeneratedPdf {
    const FIRST_PAGE: usize = 7;
    let count = pages.len();
    let outline = FIRST_PAGE + count * 2;
    let kids: Vec<String> = (0..count).map(|at| format!("{} 0 R", FIRST_PAGE + at * 2)).collect();
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R /Outlines 6 0 R >>".to_string(),
        format!("<< /Type /Pages /Kids [ {} ] /Count {count} >>", kids.join(" ")),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold >>".to_string(),
        format!("<< /Title ({}) /Creator (FerroGram) >>", escape(title)),
        format!("<< /Type /Outlines /First {outline} 0 R /Last {} 0 R /Count {count} >>", outline + count - 1),
    ];
    for (at, page) in pages.iter().enumerate() {
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> /Contents {} 0 R >>",
            FIRST_PAGE + at * 2 + 1
        ));
        let stream = content(page, at + 1, count, accent);
        objects.push(format!("<< /Length {} >>\nstream\n{stream}endstream", stream.len()));
    }
    for (at, page) in pages.iter().enumerate() {
        let before = if at > 0 { format!(" /Prev {} 0 R", outline + at - 1) } else { String::new() };
        let after = if at + 1 < count { format!(" /Next {} 0 R", outline + at + 1) } else { String::new() };
        objects.push(format!("<< /Title ({}) /Parent 6 0 R{before}{after} /Dest [{} /Fit] >>", escape(page.title), kids[at]));
    }

    let mut bytes = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut places = Vec::with_capacity(objects.len());
    for (at, object) in objects.iter().enumerate() {
        places.push(bytes.len());
        bytes.extend_from_slice(format!("{} 0 obj\n{object}\nendobj\n", at + 1).as_bytes());
    }
    let table = bytes.len();
    bytes.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
    for place in places {
        bytes.extend_from_slice(format!("{place:010} 00000 n \n").as_bytes());
    }
    bytes.extend_from_slice(
        format!("trailer\n<< /Size {} /Root 1 0 R /Info 5 0 R >>\nstartxref\n{table}\n%%EOF\n", objects.len() + 1).as_bytes(),
    );
    GeneratedPdf { filename: filename.to_string(), bytes }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_object_is_where_the_table_says() {
        for file in [release_plan(), design_notes()] {
            let text = String::from_utf8_lossy(&file.bytes[16..]).into_owned();
            let whole = |at: usize| std::str::from_utf8(&file.bytes[at..at + 12]).unwrap_or_default().to_string();
            let table = text[text.find("xref\n0 ").unwrap()..].to_string();
            let places: Vec<usize> = table.lines().filter(|line| line.ends_with(" 00000 n ")).map(|line| line[..10].parse().unwrap()).collect();
            assert_eq!(places.len(), 6 + 2 * 3);
            for (at, place) in places.iter().enumerate() {
                assert!(whole(*place).starts_with(&format!("{} 0 obj", at + 1)), "object {} of {}", at + 1, file.filename);
            }
            assert!(text.trim_end().ends_with("%%EOF"));
        }
    }
}
