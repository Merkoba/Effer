use crate::{
    e,
    encryption::{get_key_derivation, get_password, try_decrypt_bytes, try_encrypt_text},
    globals::{
        g_get_color_1, g_get_color_2, g_get_color_3, g_get_derivation, g_get_last_path,
        g_get_notes_length, g_get_notes_vec, g_get_notes_vec_item, g_get_page_size,
        g_get_password, g_get_path, g_get_row_space, g_get_source, g_get_started,
        g_get_use_colors, g_set_derivation, g_set_last_edit, g_set_last_path, g_set_password,
        g_set_path, g_set_source,
    },
    input::{ask_bool, ask_string},
    menu::create_menus,
    notes::{get_notes, goto_first_page, goto_last_page, show_error, update_notes_statics},
    other::{exit, exit_error, reset_state, show_message},
    p, s,
    settings::reset_settings,
    structs::FilePathCheckResult,
};

use std::{
    cmp::max,
    fs::{self, OpenOptions},
    io::{self, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

use colorskill::color_to_string;
use rand::{rngs::SysRng, TryRng};

// Gets a specific line from the notes
pub fn get_line(n: usize) -> String {
    if n > g_get_notes_length() {
        return s!();
    }

    g_get_notes_vec_item(n)
}

// Replaces a line from the notes with a new line
pub fn replace_line(n: usize, new_text: String) {
    let mut lines = g_get_notes_vec();
    lines[n] = new_text;
    update_file(lines.join("\n"));
}

// Swaps two lines from the notes
pub fn swap_lines(n1: usize, n2: usize) {
    let mut lines = g_get_notes_vec();
    lines.swap(n1, n2);
    update_file(lines.join("\n"));
}

// Moves a range of lines to another index
pub fn move_lines(n1: usize, n2: usize, dest: usize) {
    let mut left = g_get_notes_vec();
    let mut joined: Vec<String> = vec![];
    let mut moved = left.split_off(n1);
    let mut right = moved.split_off(n2 - n1 + 1);

    let nto = if dest < n1 {
        dest
    } else {
        dest - moved.len() + 1
    };

    joined.append(&mut left);
    joined.append(&mut right);
    joined.splice(nto..nto, moved.iter().cloned());
    update_file(joined.join("\n"));
}

// Deletes a line from the notes then updates the file
pub fn delete_lines(numbers: Vec<usize>) {
    let lines = g_get_notes_vec();
    let mut new_lines: Vec<&str> = vec![];

    for (i, line) in lines.iter().enumerate() {
        if i == 0 || !numbers.contains(&i) {
            new_lines.push(line);
        }
    }

    update_file(new_lines.join("\n"));
}

// Tries to get the user's home path
pub fn get_home_path() -> PathBuf {
    match dirs::home_dir() {
        Some(path) => path,
        None => {
            e!("Can't get your Home path.");
            exit_error();
        }
    }
}

// Gets the default file path
pub fn get_default_file_path() -> PathBuf {
    get_home_path().join(".config/effer/effer.dat")
}

// Gets the path of the file
pub fn get_file_path() -> PathBuf {
    PathBuf::from(shell_expand(&g_get_path()))
}

// Gets the path of the file's parent (if any)
pub fn get_file_parent_path() -> Option<PathBuf> {
    get_file_path()
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(|p| p.to_path_buf())
}

// Checks the existence of the file
pub fn file_path_check(path: PathBuf) -> FilePathCheckResult {
    match fs::metadata(path) {
        Ok(attr) => {
            if !attr.is_file() {
                return FilePathCheckResult::NotAFile;
            }
        }
        Err(_) => {
            return FilePathCheckResult::DoesNotExist;
        }
    }

    FilePathCheckResult::Exists
}

// Reacts to previous check of file existence
pub fn handle_file_path_check(result: FilePathCheckResult) {
    match result {
        FilePathCheckResult::Exists => {
            //
        }
        FilePathCheckResult::DoesNotExist => {
            e!(result.message());
            let answer = ask_bool("Do you want to make the file now?", false);

            if answer {
                if !create_file() {
                    exit()
                }
            } else {
                exit()
            }
        }
        FilePathCheckResult::NotAFile => {
            e!(result.message());
            e!("Nothing to do. Exiting.");
            exit_error();
        }
    }
}

// Reads the raw bytes of the active notes file
pub fn read_file_bytes(path: &Path) -> io::Result<Vec<u8>> {
    fs::read(path)
}

// Reads the file (returns empty vec on error)
pub fn get_file_bytes() -> Vec<u8> {
    match read_file_bytes(&get_file_path()) {
        Ok(bytes) => bytes,
        Err(_) => {
            e!("Can't open the file.");
            vec![]
        }
    }
}

// Generic function to read text from files
pub fn read_file(path: &str) -> Result<String, io::Error> {
    fs::read_to_string(Path::new(&shell_expand(path)))
}

// Replaces ~ and env variables to their proper form
pub fn shell_expand(path: &str) -> String {
    shellexpand::full(path)
        .map(|expanded| expanded.into_owned())
        .unwrap_or_else(|_| s!(path))
}

// Replaces /home/user with ~ if it's user's Home
pub fn shell_contract(path: &str) -> String {
    let hpath = get_home_path();

    if let Some(home) = hpath.to_str()
        && path.starts_with(home)
    {
        return path.replacen(home, "~", 1);
    }

    s!(path)
}

// Asks the user if it wants to remake the file
// Or just reset the settings to default
// Then does it if response was positive
// Variables are then updated to reflect change
pub fn reset_file() {
    p!("(f) Remake File | (s) Reset Settings");
    let ans = ask_string("Choice", "", true);

    if ans == "f" {
        p!("This will delete all the notes.");
        p!("And remake the file with a new password.");

        if ask_bool("Are you sure?", true) && create_file() {
            reset_state(get_notes(true));
        }
    } else if ans == "s" {
        p!("This will restore all settings to defaults.");
        p!("E.g: page_size, row_space, color_1");

        if ask_bool("Are you sure?", true) {
            reset_settings();
            update_header();
            create_menus();
        }
    }
}

// Atomically writes data to a file using a sibling temporary file with 0600 permissions on Unix
pub fn atomic_write_file(path: &Path, data: &[u8]) -> io::Result<()> {
    let target = if path.exists() {
        fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
    } else {
        path.to_path_buf()
    };

    if let Some(parent) = target.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }

    let file_name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("effer");
    let mut suffix = [0u8; 8];
    SysRng
        .try_fill_bytes(&mut suffix)
        .map_err(io::Error::other)?;
    let suffix_hex: String = suffix.iter().map(|b| format!("{:02x}", b)).collect();
    let tmp_name = format!(".{}.tmp.{}.{}", file_name, std::process::id(), suffix_hex);

    let tmp_path = match target.parent().filter(|p| !p.as_os_str().is_empty()) {
        Some(parent) => parent.join(tmp_name),
        None => PathBuf::from(tmp_name),
    };

    let mut options = OpenOptions::new();
    options.write(true).create_new(true);

    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }

    let write_res = (|| -> io::Result<()> {
        let mut file = options.open(&tmp_path)?;
        file.write_all(data)?;
        file.sync_all()?;
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }

    if let Err(err) = fs::rename(&tmp_path, &target) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }

    Ok(())
}

// Does the write operation to the active notes file
pub fn do_file_write(encrypted: Vec<u8>) -> bool {
    match atomic_write_file(&get_file_path(), &encrypted) {
        Ok(_) => true,
        Err(_) => {
            if g_get_started() {
                show_error("< Can't Write To File >");
                false
            } else {
                e!("Unable to write text to file.");
                exit_error();
            }
        }
    }
}

// Attempts to create the file
// It adds a default header as its only initial content
// The content is encrypted using the password
pub fn create_file() -> bool {
    let og_deriv = g_get_derivation();
    let og_pw = g_get_password();

    if !get_key_derivation() {
        g_set_derivation(og_deriv);
        g_set_password(og_pw);
        return false;
    }

    if g_get_derivation() == 0 {
        g_set_password(s!());
    } else if get_password(true).is_empty() {
        g_set_derivation(og_deriv);
        g_set_password(og_pw);
        return false;
    }

    let encrypted = match try_encrypt_text("Dummy Space") {
        Ok(bytes) => bytes,
        Err(err) => {
            e!(err.message());
            g_set_derivation(og_deriv);
            g_set_password(og_pw);
            return false;
        }
    };

    if let Some(parent) = get_file_parent_path()
        && fs::create_dir_all(parent).is_err()
    {
        e!("Can't create parent directories.");
        g_set_derivation(og_deriv);
        g_set_password(og_pw);
        return false;
    }

    if atomic_write_file(&get_file_path(), &encrypted).is_err() {
        e!("Error creating the file.");
        g_set_derivation(og_deriv);
        g_set_password(og_pw);
        return false;
    }

    true
}

// Returns the file's header
pub fn get_header() -> String {
    g_get_notes_vec_item(0)
}

// Generates a header line
pub fn format_header() -> String {
    let ps = g_get_page_size();
    let rs = g_get_row_space();
    let c1 = color_to_string(g_get_color_1());
    let c2 = color_to_string(g_get_color_2());
    let c3 = color_to_string(g_get_color_3());
    let cc = g_get_use_colors();

    format!(
        "page_size={} row_space={} color_1={} color_2={} color_3={} use_colors={}",
        ps, rs, c1, c2, c3, cc
    )
}

// Modifies the header (first line) with new settings
pub fn update_header() {
    replace_line(0, format_header());
}

// Tries to get the content of a source path
pub fn get_source_content(path: &str) {
    match read_file(path) {
        Ok(text) => {
            g_set_source(if text.is_empty() { s!() } else { text });
        }
        Err(_) => {
            if g_get_started() {
                g_set_source(s!());
                show_message("< Invalid Source Path >");
            } else {
                e!("Invalid source path.");
                exit_error();
            }
        }
    }
}

// What to do when a source path is given
// Either replaces, appends, or prepends notes
// using the source file lines
pub fn handle_source() {
    let source = g_get_source();

    if source.is_empty() {
        return;
    }

    let mut notes = g_get_notes_vec();
    let started = g_get_started();

    // If there are no notes just fill it with source
    if notes.len() == 1 {
        let mut lines: Vec<&str> = vec![&notes[0]];
        lines.extend(source.lines().filter(|s| !s.trim().is_empty()));
        update_file(lines.join("\n"));

        if started {
            goto_last_page()
        }
    }
    // If notes already exist ask what to do
    else {
        let ans = ask_string("Source: (r) Replace | (a) Append | (p) Prepend", "", true);

        match &ans[..] {
            // Replace
            "r" => {
                if ask_bool("Replace everything?", true) {
                    let mut lines: Vec<&str> = vec![&notes[0]];
                    lines.extend(source.lines().filter(|s| !s.trim().is_empty()));
                    update_file(lines.join("\n"));
                    g_set_last_edit(0);

                    if started {
                        goto_last_page()
                    }
                }
            }
            // Append
            "a" => {
                let mut lines: Vec<String> = vec![];
                lines.append(&mut notes);

                lines.append(
                    &mut source
                        .lines()
                        .filter(|s| !s.trim().is_empty())
                        .map(|s| s!(s))
                        .collect(),
                );

                update_file(lines.join("\n"));

                if started {
                    goto_last_page()
                }
            }
            // Prepend
            "p" => {
                let mut lines: Vec<String> = vec![];
                let mut notes2 = notes.split_off(1);
                lines.append(&mut notes);

                let mut new_lines: Vec<String> = source
                    .lines()
                    .filter(|s| !s.trim().is_empty())
                    .map(|s| s!(s))
                    .collect();

                lines.append(&mut new_lines);
                lines.append(&mut notes2);
                update_file(lines.join("\n"));
                g_set_last_edit(0);

                if started {
                    goto_first_page()
                }
            }
            _ => {}
        }
    }

    g_set_source(s!());
}

// Uses a source from within the program
pub fn fetch_source() {
    p!("Add notes from a plain text file.");
    let ans = ask_string("Path", &g_get_last_path(), true);

    if ans.is_empty() {
        return;
    }

    let path = shell_expand(&ans);
    g_set_last_path(s!(path));
    get_source_content(&path);
    handle_source();
}

// Changes the current notes file with another one
pub fn open_from_path() {
    p!("Open and switch to other encrypted file.");
    let ans = ask_string("Path", &g_get_last_path(), true);

    if ans.is_empty() {
        return;
    };

    let path = shell_expand(&ans);
    g_set_last_path(s!(path));

    match file_path_check(Path::new(&path).to_path_buf()) {
        FilePathCheckResult::Exists => {
            do_open_path(path, false);
        }

        FilePathCheckResult::DoesNotExist => {
            e!("File doesn't exist.");

            if ask_bool("Do you want to make the file now?", false) {
                do_open_path(path, true)
            }
        }

        FilePathCheckResult::NotAFile => {
            show_message("< Path Is Not A File >");
        }
    }
}

// Does the open from path action
pub fn do_open_path(pth: String, create: bool) {
    let opassword = g_get_password();
    let opath = g_get_path();
    let oderivation = g_get_derivation();

    g_set_password(s!());
    g_set_path(pth);

    if create && !create_file() {
        g_set_password(opassword);
        g_set_path(opath);
        g_set_derivation(oderivation);
        show_message("< Can't Create File >");
        return;
    }

    let notes_res = read_file_bytes(&get_file_path())
        .ok()
        .and_then(|bytes| try_decrypt_bytes(&bytes).ok());

    match notes_res {
        Some(notes) if !notes.is_empty() => {
            reset_state(notes);
            goto_last_page();
        }
        _ => {
            g_set_password(opassword);
            g_set_path(opath);
            g_set_derivation(oderivation);
            show_message("< Can't Decrypt File >");
        }
    }
}

// Overwrites the file with random bytes several times
// Then deletes the file and exits the program
pub fn destroy() {
    p!("This overwrites the file with random bytes several times.");
    p!("The file is then deleted and the program exits.");

    if ask_bool("Destroy the file?", true) {
        p!("Destroying...");
        let path = get_file_path();
        let file_len = fs::metadata(&path).map(|m| m.len() as usize).unwrap_or(0);
        let overwrite_len = max(10_000, file_len);
        let mut buf = vec![0u8; overwrite_len];

        for _ in 0..3 {
            if SysRng.try_fill_bytes(&mut buf).is_err() {
                e!("Can't generate random bytes.");
                break;
            }

            let res = OpenOptions::new().write(true).open(&path).and_then(|mut f| {
                f.seek(SeekFrom::Start(0))?;
                f.write_all(&buf)?;
                f.sync_all()
            });

            if res.is_err() {
                e!("Can't overwrite file.");
                break;
            }
        }

        match fs::remove_file(&path) {
            Ok(_) => exit(),
            Err(_) => show_message("< Can't Destroy File >"),
        }
    }
}

// Encrypts and saves the updated notes to the file
pub fn update_file(text: String) {
    let encrypted = match try_encrypt_text(&text) {
        Ok(bytes) if !bytes.is_empty() => bytes,
        _ => {
            if g_get_started() {
                show_error("< Error Encrypting File >");
                return;
            } else {
                e!("Unable to encrypt the file.");
                exit_error();
            }
        }
    };

    if do_file_write(encrypted) {
        update_notes_statics(text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atomic_write_creates_and_replaces_file() {
        let mut suffix = [0u8; 8];
        SysRng.try_fill_bytes(&mut suffix).unwrap();
        let name: String = suffix.iter().map(|b| format!("{:02x}", b)).collect();
        let tmp_dir = std::env::temp_dir().join(format!("effer_test_{}", name));
        let path = tmp_dir.join("notes.dat");

        atomic_write_file(&path, b"first version").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"first version");

        atomic_write_file(&path, b"second version").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"second version");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn shell_expand_does_not_panic_on_missing_env_var() {
        let path = "$EFFER_DEFINITELY_MISSING_VAR_12345/notes.dat";
        assert_eq!(shell_expand(path), path);
    }
}
