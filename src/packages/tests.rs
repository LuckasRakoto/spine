use super::*;

#[test]
fn names_of_bodies() {
    assert_eq!(command_name("\\frac{$1}{$2}"), "\\frac");
    assert_eq!(command_name("\\section*{$1}"), "\\section*");
    assert_eq!(command_name("\\toprule"), "\\toprule");
    assert_eq!(command_name("\\item "), "\\item");
    assert_eq!(signature("\\textcolor{${1:red}}{$2}"), "\\textcolor{red}{}");
    assert_eq!(signature("\\newcommand{\\$1}{$2}"), "\\newcommand{\\}{}");
}

#[test]
fn imported_packages_add_commands() {
    let none = commands_for([]);
    assert!(none.iter().any(|c| c.name == "\\section"));
    assert!(!none.iter().any(|c| c.name == "\\toprule"));
    let with = commands_for(["booktabs", "mathtools"]);
    assert!(with.iter().any(|c| c.name == "\\toprule" && c.detail.contains("booktabs")));
    // mathtools loads amsmath
    assert!(with.iter().any(|c| c.name == "\\text"));
    // \eqref is in LaTeX's list and amsmath's: once
    assert_eq!(with.iter().filter(|c| c.name == "\\eqref").count(), 1);
    let envs = environments_for(["mathtools"]);
    assert!(envs.iter().any(|(e, p)| e == "align" && p == "amsmath"));
    assert!(envs.iter().any(|(e, _)| e == "dcases"));
}

#[test]
fn every_package_is_sound() {
    for p in packages() {
        assert_eq!(packages().filter(|q| q.name == p.name).count(), 1, "{} listed twice", p.name);
        for (body, _) in p.commands {
            assert!(body.starts_with('\\') && command_name(body).len() > 1, "{body}");
        }
    }
    for (body, _) in BASE_COMMANDS {
        assert!(command_name(body).len() > 1, "{body}");
    }
}
