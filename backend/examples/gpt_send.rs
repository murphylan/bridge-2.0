use bridge_backend::gpt_adapter::GptAdapter;
fn main() {
    let body = std::env::args().nth(1).expect("body");
    let a = GptAdapter::from_env();
    let before = a.read_session().unwrap_or_default();
    println!("{:?}", a.send(&body, &before))
}
