//! Only one Mountlet runs at a time. The first one listens on a fixed local port. A
//! second start asks it to show its window, and ends.

use crate::windows::show_window_stack;
use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Duration;

const ADDRESS: &str = "127.0.0.1:47653";
const SHOW_REQUEST: &[u8; 17] = b"mountlet-v1 show\n";
const SHOW_RESPONSE: &[u8; 15] = b"mountlet-v1 ok\n";

/// `None` if a running Mountlet was asked to show instead.
pub(crate) fn acquire_instance_listener() -> Option<TcpListener> {
    match TcpListener::bind(ADDRESS) {
        Ok(listener) => return Some(listener),
        Err(error) if error.kind() == ErrorKind::AddrInUse => {
            if ask_to_show().unwrap_or(false) {
                eprintln!("[mountlet] The running Mountlet instance was asked to show.");
                return None;
            }
            // A stale/foreign listener must not make a desktop application
            // silently disappear. This process still runs, but does not
            // claim the fixed single-instance endpoint.
            eprintln!("[mountlet] {ADDRESS} belongs to another process; continuing without the fixed listener.");
        }
        Err(error) => eprintln!("[mountlet] Could not create the instance listener: {error}"),
    }
    TcpListener::bind("127.0.0.1:0").ok()
}

fn ask_to_show() -> std::io::Result<bool> {
    let limit = Duration::from_millis(500);
    let address = ADDRESS.parse().expect("valid instance address");
    let mut stream = TcpStream::connect_timeout(&address, limit)?;
    stream.set_read_timeout(Some(limit))?;
    stream.write_all(SHOW_REQUEST)?;
    let mut response = [0; SHOW_RESPONSE.len()];
    stream.read_exact(&mut response)?;
    Ok(&response == SHOW_RESPONSE)
}

/// Shows the window whenever another start of Mountlet asks for it.
pub(crate) fn serve_show_requests(listener: TcpListener, app: tauri::AppHandle) {
    std::thread::spawn(move || {
        for connection in listener.incoming() {
            let Ok(mut connection) = connection else {
                break;
            };
            if !answer(&mut connection) {
                continue;
            }
            eprintln!("[mountlet] Existing instance received a show request.");
            let ui = app.clone();
            if let Err(error) = app.run_on_main_thread(move || show_window_stack(&ui)) {
                eprintln!("[mountlet] Could not dispatch show request: {error}");
            }
        }
    });
}

/// Returns false for a program that is not Mountlet.
fn answer(connection: &mut TcpStream) -> bool {
    let mut request = [0; SHOW_REQUEST.len()];
    if connection.read_exact(&mut request).is_err() || &request != SHOW_REQUEST {
        return false;
    }
    let _ = connection.write_all(SHOW_RESPONSE);
    true
}
