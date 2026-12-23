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
`main` of 24 December 2026. Run time is the fastest of three runs, including the program's
start. Build time is with Elysium's build cache warm (the first native
build of a program on a machine also compiles the runtime, about a
minute).

| Program | Native run | Node run | Dart run | Native size | Node size |
| --- | ---: | ---: | ---: | ---: | ---: |
| fib | **15 ms** | 67 ms | 555 ms | 344 KB | 30 KB |
| loop | **90 ms** | 1060 ms | 544 ms | 344 KB | 30 KB |
| strings | **51 ms** | 82 ms | 448 ms | 1801 KB | 34 KB |
| sort | **312 ms** | 355 ms | 1025 ms | 1801 KB | 34 KB |
| nbody | **206 ms** | 217 ms | 497 ms | 393 KB | 36 KB |
| json | **58 ms** | 82 ms | 642 ms | 1801 KB | 34 KB |

(The Dart column runs `dart run`, which compiles as it starts; its start
is in every number. Dart's size is only the program's own file, without
the runtime it shares, so it isn't listed.)

What this says, plainly:

- **Native code is now the fastest on every one of these programs.** It
  was behind Node on sort (1007 ms), nbody (726 ms) and json (204 ms) at
  first. Values are now read where they are instead of copied, fields are
  found by place, conditions are plain yes-or-no, and a local variable
  that only ever holds a number is a plain machine number, with the same
  checks (an overflow or a division by zero still stops the program).
- The lead is small on `sort` and `nbody`: lists still hold values that
  carry their type. Keeping a list of numbers as plain numbers (an `[Int]`
  as whole numbers) is the next step, and these benchmarks are how we'll
  know it worked.
- A native program carries its runtime (350 KB to 1.8 MB, depending on
  what it uses; it is built for speed, while a phone app's library is
  built for size); a web page carries about 30 KB.
