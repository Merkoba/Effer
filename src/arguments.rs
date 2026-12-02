use crate::{
    e,
    file::{
        file_path_check, get_default_file_path, get_file_path, get_source_content, read_file,
        shell_expand,
    },
    globals::{
        g_set_arg_color_1, g_set_arg_color_2, g_set_arg_color_3, g_set_arg_page_size,
        g_set_arg_row_space, g_set_arg_use_colors, g_set_path, VERSION,
    },
    notes::{format_note, get_notes},
    other::{exit, exit_error},
    p, s,
    structs::{FilePathCheckResult, SettingsArgs},
};

use clap::Parser;

#[derive(Debug, Parser)]
#[command(name = "Effer", version = VERSION, about = "Encrypted CLI Notepad")]
struct Cli {
    /// Use a custom file path
    #[arg(value_name = "PATH")]
    positional_path: Option<String>,

    /// Prints all the notes instead of entering the program
    #[arg(long)]
    print: bool,

    /// Same as print but with separator newlines
    #[arg(long)]
    print2: bool,

    /// Same as print but it formats the notes
    #[arg(long)]
    fprint: bool,

    /// Same as fprint but with separator newlines
    #[arg(long)]
    fprint2: bool,

    /// Same as fprint but it disables indentation
    #[arg(long)]
    fprint3: bool,

    /// Same as fprint3 but with separator newlines
    #[arg(long)]
    fprint4: bool,

    /// Use a config TOML file to import settings
    #[arg(long, value_name = "Path")]
    config: Option<String>,

    /// Use a custom file path
    #[arg(long, value_name = "Path")]
    path: Option<String>,

    /// Creates notes from a text file
    #[arg(long, value_name = "Path")]
    source: Option<String>,

    /// Set the page size setting
    #[arg(long = "page_size", value_name = "Multiple of 5")]
    page_size: Option<String>,

    /// Set the row space setting
    #[arg(long = "row_space", value_name = "true|false")]
    row_space: Option<String>,

    /// Set the color 1 setting
    #[arg(long = "color_1", value_name = "r,g,b")]
    color_1: Option<String>,

    /// Set the color 2 setting
    #[arg(long = "color_2", value_name = "r,g,b")]
    color_2: Option<String>,

    /// Set the color 3 setting
    #[arg(long = "color_3", value_name = "r,g,b")]
    color_3: Option<String>,

    /// Set the use colors setting
    #[arg(long = "use_colors", value_name = "true|false")]
    use_colors: Option<String>,
}

// Formats decrypted notes text for non-interactive CLI print modes (skipping the header line)
pub fn format_notes_for_print(notes: &str, print_mode: &str) -> String {
    match print_mode {
        "print" => notes.lines().skip(1).collect::<Vec<&str>>().join("\n"),
        "print2" => notes.lines().skip(1).collect::<Vec<&str>>().join("\n\n"),
        "fprint" => notes
            .lines()
            .enumerate()
            .skip(1)
            .map(|(i, n)| format_note(&(i, s!(n)), false, 0, true))
            .collect::<Vec<String>>()
            .join("\n"),
        "fprint2" => notes
            .lines()
            .enumerate()
            .skip(1)
            .map(|(i, n)| format_note(&(i, s!(n)), false, 0, true))
            .collect::<Vec<String>>()
            .join("\n\n"),
        "fprint3" => notes
            .lines()
            .enumerate()
            .skip(1)
            .map(|(i, n)| format_note(&(i, s!(n)), false, 0, false))
            .collect::<Vec<String>>()
            .join("\n"),
        "fprint4" => notes
            .lines()
            .enumerate()
            .skip(1)
            .map(|(i, n)| format_note(&(i, s!(n)), false, 0, false))
            .collect::<Vec<String>>()
            .join("\n\n"),
        _ => s!(),
    }
}

// Starts the argument system and responds to actions
pub fn check_arguments() {
    let cli = Cli::parse();

    let path = if let Some(pth) = cli.positional_path {
        pth
    } else if let Some(pth) = cli.path {
        pth
    } else {
        s!(get_default_file_path().to_str().unwrap())
    };

    g_set_path(shell_expand(&path));

    let print_mode = if cli.print {
        "print"
    } else if cli.print2 {
        "print2"
    } else if cli.fprint {
        "fprint"
    } else if cli.fprint2 {
        "fprint2"
    } else if cli.fprint3 {
        "fprint3"
    } else if cli.fprint4 {
        "fprint4"
    } else {
        ""
    };

    if !print_mode.is_empty() {
        let check = file_path_check(get_file_path());

        if !matches!(check, FilePathCheckResult::Exists) {
            e!(check.message());
            exit_error();
        }

        let notes = get_notes(false);
        p!(format_notes_for_print(&notes, print_mode));
        exit();
    }

    if let Some(source_path) = cli.source {
        get_source_content(&source_path);
    }

    // Settings
    if let Some(config_path) = cli.config {
        match read_file(&config_path) {
            Ok(text) => match toml::from_str::<SettingsArgs>(&text) {
                Ok(sets) => {
                    if let Some(x) = sets.page_size {
                        g_set_arg_page_size(x);
                    }

                    if let Some(x) = sets.row_space {
                        g_set_arg_row_space(x);
                    }

                    if let Some(x) = sets.color_1 {
                        g_set_arg_color_1(x);
                    }

                    if let Some(x) = sets.color_2 {
                        g_set_arg_color_2(x);
                    }

                    if let Some(x) = sets.color_3 {
                        g_set_arg_color_3(x);
                    }

                    if let Some(x) = sets.use_colors {
                        g_set_arg_use_colors(x);
                    }
                }
                Err(_) => {
                    e!("Invalid config TOML file.");
                    exit_error();
                }
            },
            Err(_) => {
                e!("Can't read config file.");
                exit_error();
            }
        }
    } else {
        if let Some(x) = cli.page_size {
            g_set_arg_page_size(x);
        }

        if let Some(x) = cli.row_space {
            g_set_arg_row_space(x);
        }

        if let Some(x) = cli.color_1 {
            g_set_arg_color_1(x);
        }

        if let Some(x) = cli.color_2 {
            g_set_arg_color_2(x);
        }

        if let Some(x) = cli.color_3 {
            g_set_arg_color_3(x);
        }

        if let Some(x) = cli.use_colors {
            g_set_arg_use_colors(x);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn print_modes_skip_header_and_number_notes_from_one() {
        let sample = "page_size=10 row_space=false\nFirst note\nSecond note";

        assert_eq!(
            format_notes_for_print(sample, "print"),
            "First note\nSecond note"
        );
        assert_eq!(
            format_notes_for_print(sample, "print2"),
            "First note\n\nSecond note"
        );
        assert_eq!(
            format_notes_for_print(sample, "fprint"),
            "(1) First note\n(2) Second note"
        );
        assert_eq!(
            format_notes_for_print(sample, "fprint2"),
            "(1) First note\n\n(2) Second note"
        );
        assert_eq!(
            format_notes_for_print(sample, "fprint3"),
            "(1) First note\n(2) Second note"
        );
        assert_eq!(
            format_notes_for_print(sample, "fprint4"),
            "(1) First note\n\n(2) Second note"
        );
    }

    #[test]
    fn cli_parses_positional_and_flags() {
        let cli = Cli::try_parse_from([
            "effer",
            "notes.dat",
            "--fprint",
            "--page_size",
            "15",
            "--color_1",
            "10,20,30",
        ])
        .unwrap();

        assert_eq!(cli.positional_path.as_deref(), Some("notes.dat"));
        assert!(cli.fprint);
        assert_eq!(cli.page_size.as_deref(), Some("15"));
        assert_eq!(cli.color_1.as_deref(), Some("10,20,30"));
    }

    #[test]
    fn example_test_config_toml_parses() {
        let text = include_str!("../test_config.toml");
        let cfg: SettingsArgs = toml::from_str(text).expect("test_config.toml should parse");
        assert_eq!(cfg.page_size.as_deref(), Some("15"));
        assert_eq!(cfg.row_space.as_deref(), Some("false"));
        assert_eq!(cfg.color_1.as_deref(), Some("106,37,65"));
        assert_eq!(cfg.color_2.as_deref(), Some("205,236,241"));
        assert_eq!(cfg.color_3.as_deref(), Some("253,47,209"));
        assert_eq!(cfg.use_colors.as_deref(), Some("true"));
    }
}
