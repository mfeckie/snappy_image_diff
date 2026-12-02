defmodule SnappyImageDiff do
  mix_config = Mix.Project.config()
  version = mix_config[:version]

  use RustlerPrecompiled,
    otp_app: :snappy_image_diff,
    crate: :snappy_image_diff,
    version: version,
    base_url: "https://github.com/mfeckie/snappy_image_diff/releases/download/#{version}",
    force_build: System.get_env("FORCE_COMPILE") in ["1", "true"],
    nif_versions: ["2.15", "2.16", "2.17"],
    targets: [
      "aarch64-apple-darwin",
      "aarch64-unknown-linux-gnu",
      "x86_64-unknown-linux-gnu",
      "x86_64-unknown-linux-musl",
      "arm-unknown-linux-gnueabihf"
    ]

  @doc """
  Compare two images and return a tuple with the result.

  Any differences will be written to a PNG file in the same directory as the
  `before` image with the suffix `-diff`.

  Returns `{:ok, :images_match}` if the images are identical.

  Returns `{:error, :dimension_mismatch}` if the images are different sizes.

  Returns `{:error, :different, score, diff_location}` if the images are different.

  """
  def diff(before_path, after_path) do
    expanded = Path.expand(before_path)
    filename = Path.basename(expanded, ".png")
    directory = Path.dirname(expanded)

    output_path = Path.join([directory, "#{filename}-diff"])

    diff(before_path, after_path, output_path)
  end

  @doc """
  Compare two images and return a tuple with the result.

  Any differences will be written to a PNG file the path specified by `output_path`.

  Returns `{:ok, :images_match}` if the images are identical.

  Returns `{:error, :dimension_mismatch}` if the images are different sizes.

  Returns `{:error, :different, score, diff_location}` if the images are different.

  ## Examples

      iex> SnappyImageDiff.diff("test/fixtures/1a.png", "test/fixtures/1a.png", "some_destination.png")
      {:ok, :images_match}

      iex> SnappyImageDiff.diff("test/fixtures/6a.png", "test/fixtures/6a_cropped.png", "some_destination.png")
      {:error, :dimension_mismatch}

      iex> SnappyImageDiff.diff("test/fixtures/1a.png", "test/fixtures/1b.png", "test/fixtures/1a-diff")
      {:error, :different, 0.9833533452322089, "test/fixtures/1a-diff.png"}
  """
  def diff(_before, _after, _output_path), do: :erlang.nif_error(:nif_not_loaded)

  @doc """
  Compare two images and return a tuple with the result.

  Returns `{:ok, :images_match}` if the images are identical.

  Returns `{:error, :dimension_mismatch}` if the images are different sizes.

  Returns `{:error, :different, score, diff_location}` if the images are different.


  ## Examples

      iex> SnappyImageDiff.score("test/fixtures/1a.png", "test/fixtures/1a.png")
      {:ok, :images_match}

      iex> SnappyImageDiff.score("test/fixtures/6a.png", "test/fixtures/6a_cropped.png")
      {:error, :dimension_mismatch}

      iex> SnappyImageDiff.score("test/fixtures/1a.png", "test/fixtures/1b.png")
      {:error, :different, 0.9833533452322089 }
  """

  def score(_before, _after), do: :erlang.nif_error(:nif_not_loaded)

  @region_defaults [
    threshold: 4,
    dilation: 3,
    merge_distance: 64,
    min_changed_pixels: 4,
    padding: 24,
    max_regions: 6,
    max_coverage: 0.5,
    enlarge_below: 0,
    enlarge_to: 256
  ]

  @non_negative_integer_options [
    :dilation,
    :merge_distance,
    :min_changed_pixels,
    :padding,
    :max_regions,
    :enlarge_below
  ]

  @doc """
  Find the regions that differ between two PNG binaries and crop each from both.

  Returns `{:ok, %{coverage: float, regions: [region]}}`, largest region first.
  Each region is a map of `x`, `y`, `width`, `height` (the padded crop, in page
  coordinates), `changed_pixels`, `max_delta` (the largest per-channel
  difference inside the region, 0-255), `scale` (1, or the factor the crops
  were enlarged by), `baseline_png` and `current_png`.

  `coverage` is the fraction of the page the changes span. Above `:max_coverage`
  (typically a layout shift) `regions` is `[]` and the caller should show the
  full images instead.

  Errors: `:dimension_mismatch`, `:decode_error`, `:too_large` (over 50 MP).

  ## Options

    * `:threshold` - per-channel difference a pixel must exceed to count as
      changed (default `#{@region_defaults[:threshold]}`)
    * `:dilation` - radius joining nearby changed pixels, e.g. glyphs of the
      same line (default `#{@region_defaults[:dilation]}`)
    * `:merge_distance` - regions this close are merged (default
      `#{@region_defaults[:merge_distance]}`)
    * `:min_changed_pixels` - smaller regions are dropped as noise (default
      `#{@region_defaults[:min_changed_pixels]}`)
    * `:padding` - context around each crop (default `#{@region_defaults[:padding]}`)
    * `:max_regions` - (default `#{@region_defaults[:max_regions]}`)
    * `:max_coverage` - (default `#{@region_defaults[:max_coverage]}`)
    * `:enlarge_below` - crops whose long edge is shorter than this are
      enlarged with nearest-neighbour so small changes stay legible; `0`
      disables enlarging (default `#{@region_defaults[:enlarge_below]}`)
    * `:enlarge_to` - the long edge enlarged crops aim for, using a whole
      factor between 2 and 8 (default `#{@region_defaults[:enlarge_to]}`)

  Defaults are tuned against the fixtures in `test/fixtures/regions`.

  ## Examples

      iex> png = File.read!("test/fixtures/1a.png")
      iex> SnappyImageDiff.region_crops(png, png)
      {:ok, %{coverage: 0.0, regions: []}}

      iex> SnappyImageDiff.region_crops("not a png", "not a png")
      {:error, :decode_error}
  """
  def region_crops(baseline_png, current_png, opts \\ [])
      when is_binary(baseline_png) and is_binary(current_png) do
    options =
      opts
      |> Keyword.validate!(@region_defaults)
      |> Map.new(&validate_region_option/1)

    region_crops_nif(baseline_png, current_png, options)
  end

  defp validate_region_option({:threshold, value} = option) when value in 0..255, do: option

  defp validate_region_option({:enlarge_to, value} = option)
       when is_integer(value) and value > 0,
       do: option

  defp validate_region_option({:max_coverage, value}) when is_number(value) and value >= 0,
    do: {:max_coverage, value / 1}

  defp validate_region_option({key, value} = option)
       when key in @non_negative_integer_options and is_integer(value) and value >= 0,
       do: option

  defp validate_region_option({key, value}) do
    raise ArgumentError, "invalid value for #{inspect(key)}: #{inspect(value)}"
  end

  @doc false
  def region_crops_nif(_baseline_png, _current_png, _options),
    do: :erlang.nif_error(:nif_not_loaded)

  @doc """
  Downscale a PNG so its long edge is at most `max_edge`, keeping aspect ratio.

  A PNG that already fits is returned unchanged. Errors: `:decode_error`,
  `:too_large` (over 50 MP).

  ## Examples

      iex> {:ok, png} = SnappyImageDiff.fit(File.read!("test/fixtures/1a.png"), 128)
      iex> <<_::binary-size(16), width::32, height::32, _::binary>> = png
      iex> {width, height}
      {128, 64}
  """
  def fit(png, max_edge) when is_binary(png) and is_integer(max_edge) and max_edge > 0 do
    fit_nif(png, max_edge)
  end

  @doc false
  def fit_nif(_png, _max_edge), do: :erlang.nif_error(:nif_not_loaded)
end
