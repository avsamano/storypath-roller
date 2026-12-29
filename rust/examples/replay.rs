//! Runs the bot against a stand-in for Discord, for `parity/compare_bots.py`. The dice follow a fixed pattern both
//! versions share, so their rolls match. Nothing here is part of the real bot.
//!
//! Give it the database and the server's address. It reads one click per line and answers "done" after each. With a
//! gateway address as well, it connects the way the real bot does.

use std::io::BufRead;

use storypath_roller::{bot, db::Store, dice::Faces, discord::Discord, discord::Press, game::App};

struct Pattern(u32);

impl Faces for Pattern {
    fn d10(&mut self) -> i64 {
        self.0 = self.0.wrapping_mul(1_103_515_245).wrapping_add(12_345) & 0x7FFF_FFFF;
        i64::from((self.0 >> 16) % 10) + 1
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let store = Store::open(&args[0]).unwrap();
    let app = App::new(
        store,
        Discord::new("test", Some(&args[1])),
        Box::new(Pattern(1)),
    );
    if let Some(gateway) = args.get(2) {
        return bot::run(app, "test", None, Some(gateway.clone()))
            .await
            .unwrap();
    }
    app.discord.log_in().await.unwrap();
    println!("done");
    let mut chores = bot::Chores::default();
    for line in std::io::stdin().lock().lines() {
        let data: serde_json::Value = serde_json::from_str(&line.unwrap()).unwrap();
        if data["chores"] == true {
            chores.run(&app).await;
        } else if let Some(kind) = data["event"].as_str() {
            app.discord.observe(kind, &data["data"]);
        } else {
            bot::handle(&app, &Press::read(&data).unwrap()).await;
        }
        println!("done");
    }
}
