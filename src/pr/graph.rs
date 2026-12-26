//! The commits around a pull request, newest first, on three lanes: the branch
//! it goes to, its own, and the last active one of someone else.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Lane {
    #[default]
    Base,
    Own,
    Other,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Commit {
    pub id: String,
    pub title: String,
    pub author: String,
    pub mine: bool,
    pub at: u64,
    pub lane: Lane,
    pub merge: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Graph {
    pub rows: Vec<Commit>,
    pub other: Option<String>,
    /// Commits of the branch, with those that are not listed.
    pub own: usize,
}
/// Stands for the commits that are not listed.
pub const MORE: &str = "more";
impl Graph {
    /// Each lane keeps its own order, whatever the clocks say.
    pub fn weave(
        mut own: Vec<Commit>,
        base: Vec<Commit>,
        other: Vec<Commit>,
        start: Vec<Commit>,
        hidden: usize,
        name: Option<String>,
    ) -> Self {
        let count = own.len() + hidden;
        if let Some(last) = own.last().filter(|_| hidden > 0) {
            own.push(Commit {
                id: MORE.into(),
                title: match hidden {
                    1 => "1 autre commit".into(),
                    n => format!("{n} autres commits"),
                },
                at: last.at,
                lane: Lane::Own,
                ..Default::default()
            })
        }
        let mut lanes = [own, base, other].map(|l| l.into_iter().peekable());
        let mut rows = vec![];
        loop {
            let next = lanes.iter_mut().enumerate();
            let next = next.filter_map(|(i, l)| Some((l.peek()?.at, std::cmp::Reverse(i))));
            let Some((_, i)) = next.max() else { break };
            rows.extend(lanes[i.0].next())
        }
        rows.extend(start);
        Self {
            rows,
            other: name,
            own: count,
        }
    }
}
/// A line between two rows, or from a row to the end of the graph.
#[derive(Clone, Debug, PartialEq)]
pub struct Edge {
    pub from: usize,
    pub to: usize,
    pub lanes: (Lane, Lane),
}
/// Every line of the graph: down each lane, then to the commit where it starts.
pub fn edges(rows: &[Commit]) -> Vec<Edge> {
    let mut out = vec![];
    let Some(last) = rows.len().checked_sub(1) else {
        return out;
    };
    for lane in [Lane::Base, Lane::Own, Lane::Other] {
        let on: Vec<_> = (0..last).filter(|i| rows[*i].lane == lane).collect();
        for pair in on.windows(2) {
            out.push(Edge {
                from: pair[0],
                to: pair[1],
                lanes: (lane, lane),
            })
        }
        if let Some(end) = on.last() {
            out.push(Edge {
                from: *end,
                to: last,
                lanes: (lane, Lane::Base),
            })
        }
    }
    // The base has gone into the branch: the newest commit of it that was there.
    for i in (0..last).filter(|i| rows[*i].merge && rows[*i].lane == Lane::Own) {
        if let Some(to) = (i + 1..last).find(|j| rows[*j].lane == Lane::Base) {
            out.push(Edge {
                from: i,
                to,
                lanes: (Lane::Own, Lane::Base),
            })
        }
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    fn c(id: &str, at: u64, lane: Lane) -> Commit {
        Commit {
            id: id.into(),
            at,
            lane,
            ..Default::default()
        }
    }
    fn sample() -> Graph {
        Graph::weave(
            vec![c("o2", 50, Lane::Own), c("o1", 90, Lane::Own)],
            vec![c("b1", 60, Lane::Base)],
            vec![c("x1", 40, Lane::Other)],
            vec![c("start", 10, Lane::Base)],
            3,
            Some("feat/x".into()),
        )
    }
    #[test]
    fn lanes_keep_their_order_and_the_start_is_last() {
        let g = sample();
        let ids: Vec<_> = g.rows.iter().map(|r| r.id.as_str()).collect();
        // `o1` is older in the branch, although its clock is ahead.
        assert_eq!(ids, ["b1", "o2", "o1", MORE, "x1", "start"]);
        assert_eq!(g.rows[3].title, "3 autres commits");
    }
    #[test]
    fn every_lane_reaches_the_start_and_a_merge_joins_the_base() {
        let mut g = sample();
        let at = |g: &Graph| -> Vec<_> { edges(&g.rows).iter().map(|e| (e.from, e.to)).collect() };
        assert_eq!(at(&g), [(0, 5), (1, 2), (2, 3), (3, 5), (4, 5)]);
        g.rows.insert(0, c("m", 100, Lane::Own));
        g.rows[0].merge = true;
        assert!(at(&g).contains(&(0, 1)));
        assert!(edges(&[]).is_empty());
    }
}
