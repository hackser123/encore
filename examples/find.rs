//! Try the finder on pictures: `find <template source> x y w h <scene>... [min]`
use encore::finder::*;
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let load = |p: &str| Frame::from_image(&image::open(p).expect("open"));
    let n = |i: usize| a[i].parse::<i32>().expect("number");
    let t = Template::new(&load(&a[0]).crop(Rect::new(n(1), n(2), n(3), n(4)))).expect("template");
    for p in &a[5..] {
        let f = load(p);
        let t0 = std::time::Instant::now();
        let hits = find_image(&f, &t, ALL_SIZES, 0.6, 14);
        println!("{p} {}x{} {:?}", f.w, f.h, t0.elapsed());
        for h in hits {
            println!("  {:.0}%  {:?}", h.score * 100.0, h.rect);
        }
    }
}
