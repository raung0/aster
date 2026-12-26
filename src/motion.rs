//! Frame-rate independent, critically damped spring and a toroidal poster lattice.
#[derive(Clone, Copy, Debug)]
pub struct Spring {
    pub value: f32,
    pub target: f32,
    pub velocity: f32,
}
impl Spring {
    pub fn new(value: f32) -> Self {
        Self {
            value,
            target: value,
            velocity: 0.0,
        }
    }
    pub fn is_moving(self) -> bool {
        self.value != self.target || self.velocity != 0.
    }
    pub fn update(&mut self, dt: f32, rate: f32) {
        if !self.is_moving() {
            return;
        }
        let dt = dt.clamp(0.0, 0.1);
        let x = self.value - self.target;
        let v = self.velocity + rate * x;
        let decay = (-rate * dt).exp();
        self.value = self.target + (x + v * dt) * decay;
        self.velocity = (self.velocity - rate * v * dt) * decay;
        if (self.value - self.target).abs() < 0.0001 && self.velocity.abs() < 0.001 {
            self.value = self.target;
            self.velocity = 0.0;
        }
    }
    pub fn set(&mut self, v: f32) {
        *self = Self::new(v);
    }
}
/// Project a short release trajectory, rather than deciding on distance alone.
pub fn back_should_commit(progress: f32, velocity: f32) -> bool {
    progress > 0.025 && (progress + velocity.clamp(-5., 5.) * 0.16) >= 0.5
}
pub fn dimensions(n: usize) -> (i32, i32) {
    let c = ((n.max(1) as f32 * 1.8).sqrt().ceil() as i32).max(1);
    (c, ((n.max(1) as i32 + c - 1) / c).max(1))
}
pub fn index(x: i32, y: i32, n: usize) -> usize {
    if n == 0 {
        return 0;
    }
    let (c, r) = dimensions(n);
    ((y.rem_euclid(r) * c + x.rem_euclid(c)) as usize) % n
}
pub fn nearest(i: usize, n: usize, x: f32, y: f32) -> (f32, f32) {
    let (c, r) = dimensions(n);
    let bx = (i as i32 % c) as f32;
    let by = (i as i32 / c) as f32;
    (
        bx + ((x - bx) / c as f32).round() * c as f32,
        by + ((y - by) / r as f32).round() * r as f32,
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn back_release_projection() {
        assert!(back_should_commit(0.25, 2.));
        assert!(!back_should_commit(0.65, -2.));
        assert!(!back_should_commit(0.2, 0.));
        assert!(back_should_commit(0.6, 0.));
        assert!(!back_should_commit(0., 5.));
    }
    #[test]
    fn wrap_negative() {
        assert_eq!(index(-1, 0, 20), index(dimensions(20).0 - 1, 0, 20));
    }
    #[test]
    fn nearest_returns_item() {
        for n in 1..100 {
            for i in 0..n {
                let (x, y) = nearest(i, n, -32.3, 18.1);
                assert_eq!(index(x as i32, y as i32, n), i);
            }
        }
    }
    #[test]
    fn converges() {
        let mut s = Spring::new(0.);
        s.target = 2.;
        for _ in 0..120 {
            s.update(1. / 60., 12.);
        }
        assert!((s.value - 2.).abs() < 0.001);
    }
    #[test]
    fn frame_independent() {
        let mut a = Spring::new(0.);
        let mut b = a;
        a.target = 1.;
        b.target = 1.;
        for _ in 0..60 {
            a.update(1. / 60., 8.)
        }
        for _ in 0..120 {
            b.update(1. / 120., 8.)
        }
        assert!((a.value - b.value).abs() < 0.0001);
    }
}
