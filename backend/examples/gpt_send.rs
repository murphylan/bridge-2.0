use bridge_backend::gpt_adapter::GptAdapter;
fn main() {
    let body = std::env::args().nth(1).expect("body");
    println!("{:?}", GptAdapter::from_env().send(&body))
}
