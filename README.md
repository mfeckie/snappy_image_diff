# SnappyImageDiff

Elixir wrapper for [image-compare](https://github.com/ChrisRega/image-compare).

## Installation

```elixir
def deps do
  [
    {:snappy_image_diff, "~> 0.4.0"}
  ]
end
```

Precompiled NIFs are downloaded for common targets. Set `FORCE_COMPILE=1` to build
from source, which needs a Rust toolchain and `{:rustler, ">= 0.0.0", optional: true}` in your deps.

## Usage

Compare two PNG files, writing any diff image next to the first:

```elixir
SnappyImageDiff.diff("before.png", "after.png")
#=> {:error, :different, 0.98, "before-diff.png"}

SnappyImageDiff.score("before.png", "after.png")
#=> {:error, :different, 0.98}
```

Find changed regions in two PNG binaries and crop them from both images:

```elixir
{:ok, %{coverage: coverage, regions: regions}} =
  SnappyImageDiff.region_crops(baseline_png, current_png)
```

Each region reports `changed_pixels` and `max_delta`, the largest per-channel
difference (0-255). Pass `enlarge_below: 128` to enlarge crops whose long edge is
shorter than 128px with nearest-neighbour, so small changes stay legible; each
region's `scale` says by how much.

Downscale a PNG binary so its long edge fits a limit:

```elixir
{:ok, png} = SnappyImageDiff.fit(png, 1568)
```

See the docs for options and return values.

## Publishing

Bump `@version` in `mix.exs`, then push a tag with that version. CI builds the NIFs
and attaches them to a GitHub release. Once it has finished, download them and
generate the checksum file

`mix rustler_precompiled.download SnappyImageDiff --all --print`

Then publish to Hex

`mix hex.publish`

## License

SnappyImageDiff is released under the MIT License. See the LICENSE file for further
details.
