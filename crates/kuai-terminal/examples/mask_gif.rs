//! Prepare our full-canvas GIF from an indexed rotation and matching raw RGB video frames.
//! Only remove near-black pixels reachable from the border. Preserve ink inside the bag.
use std::{env, fs::File, io::Read};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args_os().collect();
    assert_eq!(args.len(),4,"mask_gif opaque.gif source.rgb output.gif");
    let mut source = File::open(&args[2])?;
    let mut reader = gif::DecodeOptions::new().read_info(File::open(&args[1])?)?;
    let (w,h) = (reader.width() as usize,reader.height() as usize);
    assert_eq!((w,h),(320,378));
    let mut encoder = gif::Encoder::new(File::create_new(&args[3])?,w as u16,h as u16,&[])?;
    encoder.set_repeat(gif::Repeat::Infinite)?;
    let mut rgb = vec![0;w*h*3];
    let mut count = 0;
    while reader.next_frame_info()?.is_some() {
        source.read_exact(&mut rgb)?;
        let mut pixels = vec![0;w*h];
        let palette = reader.palette()?.to_vec();
        assert_eq!(palette.len(),768);
        reader.read_into_buffer(&mut pixels)?;
        let mut stack = Vec::new();
        let mut clear = vec![false;w*h];
        for x in 0..w { stack.extend([x,(h-1)*w+x]); }
        for y in 0..h { stack.extend([y*w,y*w+w-1]); }
        while let Some(i) = stack.pop() {
            if clear[i] || rgb[3*i..3*i+3].iter().any(|&v| v>30) { continue; }
            clear[i]=true;
            if i%w>0 {stack.push(i-1);}
            if i%w<w-1 {stack.push(i+1);}
            if i>=w {stack.push(i-w);}
            if i+w<w*h {stack.push(i+w);}
        }
        // Reserve one palette slot for transparency at minimum color error.
        let mut freq=[0u64;256];
        for (&p,&outside) in pixels.iter().zip(&clear) {
            if !outside {freq[p as usize]+=1;}
        }
        let mut best=(u64::MAX,0,0);
        for a in 0..256 {
            for b in 0..256 {
                if a==b {continue;}
                let error=(0..3).map(|c| (palette[a*3+c] as i32-palette[b*3+c] as i32).pow(2) as u64).sum::<u64>();
                best=best.min((error*freq[a],a as u8,b as u8));
            }
        }
        let (_,key,replacement)=best;
        for (p,outside) in pixels.iter_mut().zip(clear) {
            if outside {*p=key;} else if *p==key {*p=replacement;}
        }
        encoder.write_frame(&gif::Frame {
            width:w as u16,height:h as u16,delay:5,
            dispose:gif::DisposalMethod::Background,transparent:Some(key),
            palette:Some(palette),buffer:pixels.into(),..Default::default()
        })?;
        count+=1;
    }
    assert_eq!(count,100);
    encoder.into_inner()?;
    Ok(())
}
