//! 编译存档地图的邻接关系和界面阶段名，供规则与免装客户端共用。
use std::{collections::BTreeMap, env, fmt::Write, fs, path::PathBuf};

fn main() {
    let output_dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    println!("cargo:rerun-if-changed=ui_schema.json");
    let ui: serde_json::Value =
        serde_json::from_slice(&fs::read("ui_schema.json").unwrap()).unwrap();
    let phase_labels: Vec<_> = ui["phase_labels"]
        .as_object()
        .expect("缺少阶段名表")
        .iter()
        .map(|(phase, label)| (phase, label.as_str().expect("阶段名必须是字符串")))
        .collect();
    fs::write(
        output_dir.join("phase_labels.rs"),
        format!("&{phase_labels:?}"),
    )
    .unwrap();

    println!("cargo:rerun-if-changed=src/layouts.json");
    let layouts: serde_json::Value =
        serde_json::from_slice(&fs::read("src/layouts.json").unwrap()).unwrap();
    let mut out = String::new();
    let mut arms = String::new();
    let offsets = [(0, -2), (1, -1), (1, 1), (0, 2), (-1, 1), (-1, -1)];
    for layout in layouts.as_array().unwrap() {
        let s = layout["scenario"].as_u64().unwrap();
        let size = layout["seats"].as_u64().unwrap();
        let prefix = format!("L{s}_{size}");
        let mut coords = BTreeMap::<(i64, i64), usize>::new();
        let mut links = BTreeMap::<(usize, usize), usize>::new();
        let mut vertices: Vec<(i64, i64, Vec<usize>, Vec<usize>)> = vec![];
        let mut edges: Vec<([usize; 2], Vec<usize>)> = vec![];
        let mut source = BTreeMap::new();
        writeln!(out, "static {prefix}:Layout=Layout{{cells:&[").unwrap();
        for (t, row) in layout["tiles"].as_array().unwrap().iter().enumerate() {
            let r: Vec<_> = row
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_i64().unwrap())
                .collect();
            let [
                id,
                x,
                y,
                kind,
                number,
                second,
                group,
                fog,
                dir,
                port,
                random,
            ] = r[..]
            else {
                panic!("地格格式错误")
            };
            assert!(source.insert(id, t).is_none());
            let nodes = offsets.map(|(dx, dy)| {
                let point = (x + dx, y + dy);
                let v = *coords.entry(point).or_insert_with(|| {
                    let v = vertices.len();
                    vertices.push((point.0, point.1, vec![], vec![]));
                    v
                });
                vertices[v].2.push(t);
                v
            });
            let sides: [usize; 6] = std::array::from_fn(|i| {
                let a = nodes[i];
                let b = nodes[(i + 1) % 6];
                let key = (a.min(b), a.max(b));
                let e = *links.entry(key).or_insert_with(|| {
                    let e = edges.len();
                    edges.push(([a, b], vec![]));
                    vertices[a].3.push(e);
                    vertices[b].3.push(e);
                    e
                });
                edges[e].1.push(t);
                e
            });
            let harbor = (dir >= 0).then(|| (sides[dir as usize], port));
            writeln!(out,"Cell{{source:{id},x:{x},y:{y},kind:{kind},number:{number},second:{second},group:{group},fog:{},random:{},harbor:{harbor:?},nodes:{nodes:?},edges:{sides:?}}},",fog!=0,random!=0).unwrap();
        }
        out.push_str("],nodes:&[");
        for (x, y, tiles, edges) in vertices {
            writeln!(
                out,
                "Site{{#[cfg(test)] x:{x},#[cfg(test)] y:{y},tiles:&{tiles:?},edges:&{edges:?}}},"
            )
            .unwrap();
        }
        out.push_str("],edges:&[");
        for (ends, tiles) in edges {
            writeln!(out, "Edge{{ends:{ends:?},tiles:&{tiles:?}}},").unwrap();
        }
        let index = |key: &str| layout[key].as_i64().and_then(|id| source.get(&id)).copied();
        writeln!(
            out,
            "],robber:{:?},pirate:{:?}}};",
            index("robber"),
            index("pirate")
        )
        .unwrap();
        let range = match size {
            2 => "2",
            3 => "3",
            4 if s > 0 && s < 5 => "4",
            4 => "3..=4",
            6 => "5..=6",
            _ => unreachable!(),
        };
        writeln!(arms, "({s},{range})=>&{prefix},").unwrap();
    }
    writeln!(
        out,
        "pub fn layout(s:u8,n:usize)->&'static Layout{{match(s,n){{{arms}_=>&L0_4}}}}"
    )
    .unwrap();
    fs::write(output_dir.join("atlas.rs"), out).unwrap();
}
