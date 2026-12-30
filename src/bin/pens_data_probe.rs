#[path = "../portal.rs"]
mod portal;

use portal::{PortalError, fetch_logbook_entries, fetch_student_identity};
use std::process::ExitCode;

fn masked_nrp(nrp: Option<&str>) -> String {
    match nrp {
        Some(value) if value.len() >= 4 => {
            format!("{}****{}", &value[..2], &value[value.len() - 2..])
        }
        Some(_) => "****".to_string(),
        None => "<tidak ditemukan>".to_string(),
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    dotenvy::dotenv().ok();

    let username = match std::env::var("PENS_EMAIL") {
        Ok(value) if !value.trim().is_empty() => value.trim().to_string(),
        _ => {
            eprintln!("[ERROR] PENS_EMAIL tidak ditemukan.");
            return ExitCode::FAILURE;
        }
    };
    let password = match std::env::var("PENS_PASSWORD") {
        Ok(value) if !value.trim().is_empty() => value,
        _ => {
            eprintln!("[ERROR] PENS_PASSWORD tidak ditemukan.");
            return ExitCode::FAILURE;
        }
    };

    println!("[PENS DATA PROBE]");

    let client = match portal::authenticate_pens(&username, &password).await {
        Ok(client) => {
            println!("[OK] Authenticated session detected");
            client
        }
        Err(error) => {
            eprintln!("[ERROR] Autentikasi gagal: {}", error);
            return ExitCode::FAILURE;
        }
    };

    let identity = match fetch_student_identity(&client).await {
        Ok(identity) => {
            println!("[OK] Student identity retrieved");
            println!("Student:");
            println!("- NRP: {}", masked_nrp(identity.nrp.as_deref()));
            println!(
                "- Name: {}",
                identity.nama.as_deref().unwrap_or("<tidak ditemukan>")
            );
            println!(
                "- Program: {}",
                identity
                    .program_studi
                    .as_deref()
                    .unwrap_or("<tidak ditemukan>")
            );
            println!(
                "- Semester: {}",
                identity.semester.as_deref().unwrap_or("<tidak ditemukan>")
            );
            Some(identity)
        }
        Err(error) => {
            eprintln!("[WARN] Student identity tidak lengkap: {}", error);
            None
        }
    };

    let Some(identity) = identity else {
        eprintln!("[ERROR] Logbook tidak bisa diminta tanpa identitas mahasiswa.");
        return ExitCode::FAILURE;
    };

    match fetch_logbook_entries(&client, &identity, 1).await {
        Ok(entries) => {
            println!("[OK] Logbook table detected");
            println!("[OK] Logbook entries parsed");
            println!("Total portal entries: {}", entries.len());
            println!("Imported entries: 0");
            println!("Skipped duplicates: 0");
            println!("Ambiguous entries: 0");
        }
        Err(PortalError::LogbookTableNotFound) => {
            println!("[INFO] Logbook page retrieved");
            println!("[BLOCKED] No read-only history table found on the inspected endpoint");
            println!("Total portal entries: 0");
        }
        Err(error) => {
            eprintln!("[ERROR] Logbook retrieval gagal: {}", error);
        }
    }

    println!("Data retrieval completed.");
    ExitCode::SUCCESS
}
