use super::Rng;
use crate::tests::Temp;
use std::{fs, process::Command};

#[test]
fn reference_c() {
    let temp = Temp::new();
    let source = temp.0.join("reference.c");
    let exe = temp.0.join("reference");
    fs::write(
        &source,
        r#"#include <stdint.h>
#include <stdio.h>
static uint64_t rotate(uint64_t x,int k){return (x<<k)|(x>>(64-k));}
int main(void){
 uint64_t a=1,b=2,c=3,d=4;
 for(int i=0;i<1000;i++){
  printf("%llu\n",(unsigned long long)(rotate(5*b,7)*9));
  uint64_t t=b<<17;
  c^=a; d^=b; b^=c; a^=d; c^=t; d=rotate(d,45);
 }
 return 0;
}"#,
    )
    .unwrap();
    assert!(
        Command::new("/usr/bin/xcrun")
            .arg("clang")
            .arg(source)
            .arg("-o")
            .arg(&exe)
            .status()
            .unwrap()
            .success()
    );
    let output = Command::new(exe).output().unwrap();
    assert!(output.status.success());
    let mut rng = Rng([1, 2, 3, 4]);
    let values: Vec<_> = (0..1000).map(|_| rng.next_u64()).collect();
    assert_eq!(&values[..3], &[11520, 0, 1509978240]);
    assert_eq!(
        values,
        String::from_utf8(output.stdout)
            .unwrap()
            .lines()
            .map(|v| v.parse::<u64>().unwrap())
            .collect::<Vec<_>>()
    );
}

#[test]
fn seeded() {
    let mut a = Rng::from_seed(42);
    let mut b = Rng::from_seed(42);
    for _ in 0..1000 {
        assert_eq!(a.next_u64(), b.next_u64());
    }
    assert_eq!(a.next_u32(), (b.next_u64() >> 32) as u32);
    let mut bytes = [0; 9];
    a.fill(&mut bytes);
    assert_eq!(&bytes[..8], &b.next_u64().to_le_bytes());
    assert_eq!(bytes[8], b.next_u64() as u8);
    assert_eq!(a.pick::<u8>(&[]), None);
    assert_eq!(a.pick(&[9]), Some(&9));
    assert!(!a.chance(1, 0));
    assert!(!a.chance(0, 1));
    assert!(a.chance(1, 1));
    assert_ne!(Rng::from_entropy().unwrap().0, [0; 4]);
}

#[test]
fn below_distribution() {
    let mut rng = Rng::from_seed(42);
    let mut counts = [0; 7];
    for _ in 0..70000 {
        counts[rng.below(7) as usize] += 1;
    }
    let chi = counts
        .iter()
        .map(|&n| (f64::from(n) - 10000.).powi(2) / 10000.)
        .sum::<f64>();
    assert!(chi < 22.46, "{chi}");
    assert_eq!(rng.below(0), 0);
    for n in [1, 2, 3, 7, (1 << 63) + 1] {
        for _ in 0..10000 {
            assert!(rng.below(n) < n)
        }
    }
}

#[test]
fn splitmix_state() {
    assert_eq!(
        Rng::from_seed(0).0,
        [
            0xe220a8397b1dcdaf,
            0x6e789e6aa1b965f4,
            0x06c45d188009454f,
            0xf88bb8a8724c81ec
        ]
    );
}
