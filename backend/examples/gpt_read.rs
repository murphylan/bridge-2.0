use bridge_backend::gpt_adapter::GptAdapter;
fn main() {
    let a = GptAdapter::from_env();
    match a.read_session() {
        Ok(t) => println!(
            "rows={} last_role={}",
            t.len(),
            t.last().map(|x| x.role.as_str()).unwrap_or("")
        ),
        Err(e) => println!("error={e}"),
    }
}
