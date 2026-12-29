//! Ask a world what it is: `cargo run -p dtnet --example describe -- ADDRESS`

fn main() {
    let (addr, key) = dtnet::parse_addr(&std::env::args().nth(1).expect("which address?"));
    match dtnet::describe(&addr, key.as_deref()) {
        Ok(w) => println!("{} ({} here, {} portals)", w.name, w.here, w.links.len()),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}
