# Benchmarks

Six small programs, each built for native code, Node and Dart with
`--release`, timed, and checked to print the same answer everywhere.
The runner is written in Elysium.

```sh
elysium run benchmarks/run.ely                          # the table
elysium run benchmarks/run.ely -- --save now.json        # and the numbers
elysium run benchmarks/run.ely -- --compare before.json  # fails when a program runs clearly slower or got bigger
```

`ELYSIUM=path/to/elysium` picks the compiler. CI runs it on every pull
request against main's numbers (`benchmarks` job in `.github/workflows/ci.yml`).

| Program | What it stresses |
| --- | --- |
| `fib` | function calls (the 32nd Fibonacci number, recursively) |
| `loop` | a tight loop over whole numbers (30 million times) |
| `strings` | building, joining and splitting 200,000 strings |
| `sort` | a merge sort by hand over 300,000 numbers (lists, slices) |
| `nbody` | floating-point arithmetic on objects (the classic n-body benchmark, 100,000 steps) |
| `json` | turning 5,000 records into JSON and back, 20 times |

## Results

Apple M3 Pro, 18 GB, macOS 26.6; Node 26.12, Dart 3.14; Elysium at
`e9e8639`. Run time is the fastest of three runs, including the program's
start. Build time is with Elysium's build cache warm (the first native
build of a program on a machine also compiles the runtime, about a
minute).

| Program | Native run | Node run | Dart run | Native size | Node size |
| --- | ---: | ---: | ---: | ---: | ---: |
| fib | **15 ms** | 77 ms | 555 ms | 328 KB | 30 KB |
| loop | **790 ms** | 1107 ms | 594 ms | 344 KB | 30 KB |
| strings | **81 ms** | 89 ms | 634 ms | 1316 KB | 34 KB |
| sort | 1007 ms | **425 ms** | 1488 ms | 1332 KB | 34 KB |
| nbody | 726 ms | **222 ms** | 535 ms | 425 KB | 36 KB |
| json | 204 ms | **95 ms** | 788 ms | 1575 KB | 34 KB |

(The Dart column runs `dart run`, which compiles as it starts; its start
is in every number. Dart's size is only the program's own file, without
the runtime it shares, so it isn't listed.)

What this says, plainly:

- **Native code is fastest at plain calls and arithmetic on numbers**
  (`fib`), as it should be.
- **Native code is slower than Node where programs share lists and
  objects** (`sort`, `nbody`, `json`): every shared value is counted and
  checked when it's changed, which Node's garbage collector doesn't pay
  for. `loop` beats Node, but not Dart. This is the first thing to make
  faster, and these benchmarks are how we'll know it is.
- A native program carries its runtime (300 KB to 1.5 MB, depending on
  what it uses); a web page carries about 30 KB.
