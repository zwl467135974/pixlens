
#[cfg(test)]
mod probe {
    use super::*;
    #[test]
    #[ignore]
    fn probe_api_json() {
        let body = http_get_string(RELEASE_API).unwrap();
        let v: serde_json::Value = serde_json::from_str(&body).unwrap();
        println!("top keys: {:?}", v.as_object().map(|o| o.keys().collect::<Vec<_>>()));
        let a = &v["assets"];
        println!("assets kind: {}", if a.is_array() { "array" } else if a.is_null() { "null" } else { "object" });
        if let Some(arr) = a.as_array() {
            for it in arr {
                println!("asset keys: {:?}", it.as_object().map(|o| o.keys().collect::<Vec<_>>()));
                println!("  name={} size={} url={}", it["name"], it["size"], it["browser_download_url"]);
            }
        } else if let Some(o) = a.as_object() {
            println!("assets obj keys: {:?}", o.keys().collect::<Vec<_>>());
            if let Some(list) = o.get("list").and_then(|x| x.as_array()) {
                for it in list {
                    println!("  name={} size={} url={}", it["name"], it["size"], it["browser_download_url"]);
                }
            }
        }
    }
}
