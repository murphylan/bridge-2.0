use bridge_backend::gpt_adapter::GptAdapter;
fn main(){let body=std::env::args().nth(1).expect("body");let a=GptAdapter::from_env();match a.send(&body){Ok(v)=>println!("fresh_echo={v}"),Err(e)=>println!("error={e}")}}
