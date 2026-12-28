//! Recent values for a graph.

/// The last `N` values, oldest first. The storage is inside the struct, so it never allocates.
#[derive(Debug, Clone)]
pub struct History<const N: usize> {
    values: [f32; N],
    /// Where the next value goes. Once full, this is also the oldest value.
    next: usize,
    len: usize,
}

impl<const N: usize> History<N> {
    pub const fn new() -> Self {
        const { assert!(N > 0, "a history needs room for at least one value") };
        Self { values: [0.0; N], next: 0, len: 0 }
    }

    /// Adds a value and drops the oldest one when full. Push `f32::NAN` to leave a gap.
    pub fn push(&mut self, value: f32) {
        self.values[self.next] = value;
        self.next = (self.next + 1) % N;
        self.len = (self.len + 1).min(N);
    }

    pub fn clear(&mut self) {
        self.next = 0;
        self.len = 0;
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// From the oldest value to the newest.
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = f32> + ExactSizeIterator + '_ {
        let oldest = (self.next + N - self.len) % N;
        (0..self.len).map(move |i| self.values[(oldest + i) % N])
    }

    pub fn latest(&self) -> Option<f32> {
        self.iter().next_back()
    }

    /// The largest value, ignoring gaps. Useful for scaling a graph.
    pub fn max(&self) -> Option<f32> {
        self.iter().filter(|value| !value.is_nan()).reduce(f32::max)
    }
}

impl<const N: usize> Default for History<N> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values<const N: usize>(history: &History<N>) -> Vec<f32> {
        history.iter().collect()
    }

    #[test]
    fn starts_empty() {
        let history = History::<4>::new();
        assert!(history.is_empty());
        assert_eq!(history.latest(), None);
        assert_eq!(history.max(), None);
        assert!(values(&history).is_empty());
    }

    #[test]
    fn keeps_order_before_and_after_wrapping() {
        let mut history = History::<3>::new();
        history.push(1.0);
        history.push(2.0);
        assert_eq!(values(&history), [1.0, 2.0]);
        history.push(3.0);
        assert_eq!(values(&history), [1.0, 2.0, 3.0]);
        history.push(4.0);
        history.push(5.0);
        assert_eq!(values(&history), [3.0, 4.0, 5.0]);
        assert_eq!(history.len(), 3);
        assert_eq!(history.latest(), Some(5.0));
    }

    #[test]
    fn works_with_one_slot() {
        let mut history = History::<1>::new();
        history.push(1.0);
        history.push(2.0);
        assert_eq!(values(&history), [2.0]);
    }

    #[test]
    fn max_ignores_gaps() {
        let mut history = History::<4>::new();
        history.push(f32::NAN);
        assert_eq!(history.max(), None);
        history.push(2.0);
        history.push(1.0);
        assert_eq!(history.max(), Some(2.0));
        assert_eq!(history.len(), 3);
    }

    #[test]
    fn clear_forgets_everything() {
        let mut history = History::<2>::new();
        history.push(1.0);
        history.push(2.0);
        history.push(3.0);
        history.clear();
        assert!(history.is_empty());
        history.push(4.0);
        assert_eq!(values(&history), [4.0]);
    }
}
