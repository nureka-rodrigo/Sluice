/// Run `work` on every item, and say how many it did. One that fails does not
/// keep the rest from being tried, and the first failure is the answer.
pub(crate) fn each<T, E>(
    items: impl IntoIterator<Item = T>,
    mut work: impl FnMut(T) -> std::result::Result<(), E>,
) -> std::result::Result<usize, E> {
    let mut done = 0;
    let mut failed = None;
    for item in items {
        match work(item) {
            Ok(()) => done += 1,
            Err(e) => failed = failed.or(Some(e)),
        }
    }
    failed.map_or(Ok(done), Err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_failure_does_not_stop_the_rest() {
        let mut tried = Vec::new();
        let result = each([1, 2, 3, 4], |n| {
            tried.push(n);
            if n % 2 == 0 {
                Err(n)
            } else {
                Ok(())
            }
        });
        assert_eq!((result, tried), (Err(2), vec![1, 2, 3, 4]));
        assert_eq!(each([1, 3], |_| Ok::<(), ()>(())), Ok(2));
    }
}
