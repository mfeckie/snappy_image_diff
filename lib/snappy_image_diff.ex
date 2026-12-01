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
    max_coverage: 0.5
  ]

  @non_negative_integer_options [:dilation, :merge_distance, :min_changed_pixels, :padding, :max_regions]

  @doc """
  Find the regions that changed between two PNGs and crop each one from both images.

  Takes PNG binaries rather than paths. Returns

      {:ok, %{coverage: float, regions: [region]}}

  where each region is

      %{x: integer, y: integer, width: integer, height: integer,
        changed_pixels: integer, baseline_png: binary, current_png: binary}

  `x`, `y`, `width` and `height` describe the padded crop rectangle in page
  coordinates, so they line up with `baseline_png` and `current_png`. Regions are
  ordered by `changed_pixels`, largest first.

  `coverage` is the fraction of the image covered by all changed regions (unpadded,
  before `:max_regions` is applied). When it exceeds `:max_coverage`, `regions` is
  `[]` and no crops are encoded: the change is too widespread for crops to be
  useful, typically a layout shift, and a full view should be shown instead.

  Errors: `{:error, :dimension_mismatch}`, `{:error, :decode_error}` (not a PNG),
  `{:error, :too_large}` (over 50 megapixels).

  ## Options

    * `:threshold` - a pixel is changed when any RGBA channel differs by more than
      this. Defaults to `#{@region_defaults[:threshold]}`.
    * `:dilation` - radius in pixels used to join nearby changed pixels into one
      region. Defaults to `#{@region_defaults[:dilation]}`.
    * `:merge_distance` - regions whose bounding boxes are at most this many pixels
      apart are merged. Defaults to `#{@region_defaults[:merge_distance]}`.
    * `:min_changed_pixels` - regions with fewer changed pixels are dropped as
      noise. Defaults to `#{@region_defaults[:min_changed_pixels]}`.
    * `:padding` - pixels of context added around each region, clamped to the
      image. Defaults to `#{@region_defaults[:padding]}`.
    * `:max_regions` - at most this many regions are returned. Defaults to
      `#{@region_defaults[:max_regions]}`.
    * `:max_coverage` - see above. Defaults to `#{@region_defaults[:max_coverage]}`.

  ## Choosing the defaults

  Tuned against headless Chrome renders of a Tailwind-style page in
  `test/fixtures/regions` (see `generate.sh` there), comparing a baseline with
  one change at a time:

    * `:threshold` of 4 keeps a `shadow-md` to `shadow-sm` change detectable;
      at 16 it disappears entirely. 1px border colour changes (`gray-200` to
      `gray-300`) and ring width changes survive any threshold up to 16. Uniform
      jitter of ±2 per channel produces nothing.
    * `:min_changed_pixels` of 4 drops isolated 1-2px speckles, which otherwise
      each become a region.
    * `:dilation` of 3 joins the glyphs of changed text into lines: without it
      a recoloured paragraph is 84 separate components, with it 2. A 1px
      border change on a card is one connected outline either way, so it comes
      out as a single region rather than four slivers.
    * `:merge_distance` of 64 bridges the gaps between page sections (24-48px
      in the fixture), so a 4px layout shift merges into a few large regions
      whose coverage (0.55) crosses `:max_coverage`. At 24 the shift splits
      into seven full-width strips at 0.39 coverage and would be cropped.
      Changes about 600px apart stay separate regions.
    * `:padding` of 24 and `:max_regions` of 6 follow the consumer's design.

  Coverage depends on how much of the page is unchanged whitespace: a layout
  shift on a sparse page covers less of it. A caller that wants a stricter
  fallback can lower `:max_coverage`, or treat `length(regions) ==
  max_regions` as a sign that crops are incomplete.

  ## Examples

      iex> png = File.read!("test/fixtures/1a.png")
      iex> SnappyImageDiff.region_crops(png, png)
      {:ok, %{coverage: 0.0, regions: []}}

      iex> SnappyImageDiff.region_crops(File.read!("test/fixtures/6a.png"), File.read!("test/fixtures/6a_cropped.png"))
      {:error, :dimension_mismatch}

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
  Downscale a PNG so its long edge is at most `max_edge` pixels, preserving aspect ratio.

  Returns `{:ok, png}`. A PNG already within bounds is returned as-is without being
  re-encoded. Resampling uses Lanczos3 so small text stays legible.

  Errors: `{:error, :decode_error}` (not a PNG), `{:error, :too_large}` (over 50
  megapixels).

  ## Examples

      iex> {:ok, png} = SnappyImageDiff.fit(File.read!("test/fixtures/1a.png"), 128)
      iex> <<_::binary-size(16), width::32, height::32, _::binary>> = png
      iex> {width, height}
      {128, 64}

      iex> png = File.read!("test/fixtures/1a.png")
      iex> SnappyImageDiff.fit(png, 1568) == {:ok, png}
      true

      iex> SnappyImageDiff.fit("not a png", 1568)
      {:error, :decode_error}
  """
  def fit(png, max_edge) when is_binary(png) and is_integer(max_edge) and max_edge > 0 do
    fit_nif(png, max_edge)
  end

  @doc false
  def fit_nif(_png, _max_edge), do: :erlang.nif_error(:nif_not_loaded)
end
