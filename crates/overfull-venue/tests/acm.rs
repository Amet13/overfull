use overfull_venue::{
    ProfileRef, TexFile, VenueContext, acm_front_matter_problems, resolve_profile,
    venue_profile_data,
};

fn run(profile: &str, src: &str) -> Vec<String> {
    let profile = resolve_profile(ProfileRef::Name(profile), venue_profile_data()).unwrap();
    let files = [TexFile {
        path: "main.tex".into(),
        content: src.into(),
    }];
    let ctx = VenueContext {
        tex_files: Some(&files),
        ..VenueContext::default()
    };
    acm_front_matter_problems(&profile, &ctx)
        .into_iter()
        .map(|p| {
            format!(
                "{}:{}",
                p.message,
                p.location.and_then(|l| l.line).unwrap_or(0)
            )
        })
        .collect()
}

#[test]
fn missing_concepts_and_rights() {
    let got = run(
        "acm-sigconf",
        "\\documentclass[sigconf]{acmart}\n\\begin{document}\n\\maketitle\n\\end{document}\n",
    );
    assert_eq!(got.len(), 2, "{got:?}");
    assert!(got[0].starts_with("No CCS concepts"));
    assert!(got[1].starts_with("No rights"));
}

#[test]
fn template_defaults_are_reported_with_lines() {
    let got = run(
        "acm-sigconf",
        "\\documentclass[sigconf]{acmart}\n\\setcopyright{acmlicensed}\n\\acmDOI{XXXXXXX.XXXXXXX}\n\\acmISBN{978-1-4503-XXXX-X/2018/06}\n\\acmConference[Conference acronym 'XX]{Make sure to enter the correct conference title}{June 2018}{Woodstock, NY}\n\\ccsdesc[500]{Do Not Use This Code~Generate the Correct Terms}\n",
    );
    assert_eq!(got.len(), 4, "{got:?}");
    assert!(
        got.iter()
            .any(|g| g.contains("acmDOI") && g.ends_with(":3"))
    );
    assert!(
        got.iter()
            .any(|g| g.contains("ccsdesc") && g.ends_with(":6"))
    );
}

#[test]
fn filled_front_matter_is_clean() {
    let got = run(
        "acm-sigconf",
        "\\documentclass{acmart}\n\\setcopyright{rightsretained}\n\\acmDOI{10.1145/1234567.1234568}\n\\ccsdesc[500]{Information systems~Retrieval}\n",
    );
    assert_eq!(got.len(), 0, "{got:?}");
}

#[test]
fn other_profiles_are_not_checked() {
    assert_eq!(run("paper", "\\documentclass{acmart}").len(), 0);
}
