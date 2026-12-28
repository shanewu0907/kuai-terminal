//! Time-based motion. A loop traverses the complete comma-separated sequence.
use std::hash::{BuildHasher,RandomState};

pub const NAMES:&str="spin,reverse,pingpong,direction,fade,bounce,shake,random";
pub fn valid(text:&str)->bool {
    text.len()<=256 && text.split(',').all(|s| NAMES.split(',').any(|v| s==v))
}
pub struct Sequence { actions:Vec<String>, seed:u64 }
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct Pose { pub frame:usize, pub x:usize, pub y:usize, pub light:u8 }
impl Sequence {
    pub fn new(text:&str)->Self {
        Self { actions:text.split(',').map(str::to_owned).collect(),seed:RandomState::new().hash_one("motion") }
    }
    pub fn count(&self)->usize {self.actions.len()}
    pub fn at(&self,turns:f64,n:usize)->Pose {
        let step=(turns+1e-12).floor() as usize;
        let phase=(turns-step as f64).max(0.);
        let mut mode=self.actions[step%self.count()].as_str();
        if matches!(mode,"random"|"direction") {
            let choices=["spin","reverse","pingpong","fade","bounce","shake"];
            let pick=self.seed.wrapping_add((step as u64).wrapping_mul(0x9e3779b97f4a7c15));
            mode=choices[((pick^(pick>>32))%if mode=="direction"{2}else{6}) as usize];
        }
        let t=std::f64::consts::TAU*phase;
        let forward=((turns*n as f64+1e-9) as usize)%n;
        let mut pose=Pose{frame:forward,x:0,y:0,light:255};
        match mode {
            "reverse"=>pose.frame=(n-forward)%n,
            "pingpong"=>pose.frame=(((1.-(2.*phase-1.).abs())*(n-1) as f64).round() as usize).min(n-1),
            "bounce"=>pose.y=(3.*(1.-(t.sin()).abs())).round() as usize,
            "shake"=>pose.x=(3.+3.*(2.*t).sin()).round() as usize,
            "fade"=>pose.light=(255.*(0.5-0.5*t.cos())).round() as u8,
            _=>{}
        }
        pose
    }
    pub fn padding(&self)->(u16,u16) {
        let has=|v:&str|self.actions.iter().any(|a| a==v||a=="random");
        (if has("shake"){6}else{0}, if has("bounce"){3}else{0})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]fn phases(){
        let m=Sequence::new("spin,reverse,pingpong,bounce,shake,fade");
        assert_eq!(m.at(0.25,100).frame,25);
        assert_eq!(m.at(1.25,100).frame,75);
        assert_eq!(m.at(2.25,100).frame,m.at(2.75,100).frame);
        assert_ne!(m.at(3.,100).y,m.at(3.25,100).y);
        assert_ne!(m.at(4.125,100).x,m.at(4.375,100).x);
        assert_eq!(m.at(5.5,100).light,255);
        assert_eq!(m.at(5.,100).light,0);
        assert_eq!(m.at(6.25,100).frame,25);
        assert!(!valid("spin,,reverse"));
    }
}
