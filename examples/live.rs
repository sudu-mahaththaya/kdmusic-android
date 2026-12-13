//! Live smoke against music.youtube.com (signed out):
//! home feed -> first card's playlist -> search -> resolve+fetch one AAC stream.
//! Run: cargo run --example live
use rodio::Source as _;
use ytmusic::core::Client;

fn main() {
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
    rt.block_on(async {
        let c = Client::new();
        let (home, cards) = c.home().await.expect("home");
        println!("HOME {} songs, {} cards", home.len(), cards.len());
        for t in home.iter().take(2) { println!("  song {} — {} [{:?}]", t.title, t.artist_line(), t.duration); }
        for cd in cards.iter().take(3) { println!("  card {} — {} [{}]", cd.title, cd.subtitle, cd.browse_id); }

        let mut track = home.first().cloned();
        if let Some(card) = cards.first() {
            let pl = c.playlist_tracks(&card.browse_id).await.expect("playlist");
            println!("PLAYLIST {:?} -> {} tracks", card.title, pl.len());
            for t in pl.iter().take(2) { println!("  {} — {} [{:?}]", t.title, t.artist_line(), t.duration); }
            track = track.or_else(|| pl.first().cloned());
        }

        let hits = c.search_songs("daft punk one more time").await.expect("search");
        println!("SEARCH {} tracks", hits.len());
        for t in hits.iter().take(2) { println!("  {} — {} [{:?}] thumb={:?}", t.title, t.artist_line(), t.duration, t.thumb); }
        let track = track.or_else(|| hits.first().cloned()).expect("a track anywhere");

        let s = c.aac_stream(&track.id).await.expect("aac_stream");
        println!("STREAM {} size={} dur_ms={}", track.id, s.size, s.duration_ms);
        let bytes = c.fetch_stream(&s).await.expect("fetch");
        println!("FETCHED {} bytes, mp4sig={:?}", bytes.len(), &bytes[4..8]);
        assert!(bytes.len() > 100_000, "stream suspiciously small");
        // The exact decoder the player uses must read it (MP4 AAC).
        let dec = rodio::Decoder::new(std::io::Cursor::new(bytes)).expect("rodio decode");
        println!("DECODED duration={:?}", dec.total_duration());
        assert!(dec.total_duration().map(|d| d.as_secs()).unwrap_or(0) > 60);
        println!("LIVE_SMOKE_OK");
    });
}

