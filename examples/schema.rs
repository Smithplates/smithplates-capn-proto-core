use std::io::{self, Read};

use smithplates_capn_proto_core::Plan;

fn main() -> anyhow::Result<()> {
    let mut ast = Vec::new();
    io::stdin().read_to_end(&mut ast)?;
    print!("{}", Plan::from_json(&ast, "demo#Record")?.schema());
    Ok(())
}
