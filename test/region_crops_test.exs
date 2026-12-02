defmodule SnappyImageDiff.RegionCropsTest do
  use ExUnit.Case, async: true

  import SnappyImageDiff.PngHelpers

  defp pair(n), do: {File.read!("test/fixtures/#{n}a.png"), File.read!("test/fixtures/#{n}b.png")}

  test "identical images have no regions and zero coverage" do
    png = File.read!("test/fixtures/1a.png")

    assert SnappyImageDiff.region_crops(png, png) == {:ok, %{coverage: 0.0, regions: []}}
  end

  test "each region carries crops matching its rectangle, largest first" do
    {baseline, current} = pair(3)
    {image_width, image_height} = dimensions(baseline)

    assert {:ok, %{coverage: coverage, regions: [_ | _] = regions}} =
             SnappyImageDiff.region_crops(baseline, current)

    assert coverage > 0.0 and coverage <= 0.5

    for region <- regions do
      assert region.x >= 0 and region.x + region.width <= image_width
      assert region.y >= 0 and region.y + region.height <= image_height
      assert region.changed_pixels > 0
      assert dimensions(region.baseline_png) == {region.width, region.height}
      assert dimensions(region.current_png) == {region.width, region.height}
      assert region.baseline_png != region.current_png
    end

    counts = Enum.map(regions, & &1.changed_pixels)
    assert counts == Enum.sort(counts, :desc)
  end

  test "regions report their largest channel difference and are not enlarged by default" do
    {baseline, current} = pair(3)

    {:ok, %{regions: regions}} = SnappyImageDiff.region_crops(baseline, current)

    for region <- regions do
      assert region.max_delta in 5..255
      assert region.scale == 1
    end
  end

  test "crops shorter than enlarge_below are enlarged by a whole factor" do
    {baseline, current} = pair(3)
    {:ok, %{regions: plain}} = SnappyImageDiff.region_crops(baseline, current, merge_distance: 0)
    small = Enum.min_by(plain, &max(&1.width, &1.height))
    long_edge = max(small.width, small.height)

    {:ok, %{regions: enlarged}} =
      SnappyImageDiff.region_crops(baseline, current,
        merge_distance: 0,
        enlarge_below: long_edge + 1,
        enlarge_to: long_edge * 3
      )

    region = Enum.find(enlarged, &({&1.x, &1.y} == {small.x, small.y}))
    assert region.scale == 3
    assert {region.width, region.height} == {small.width, small.height}
    assert dimensions(region.baseline_png) == {small.width * 3, small.height * 3}
    assert dimensions(region.current_png) == {small.width * 3, small.height * 3}
    assert region.max_delta == small.max_delta

    for other <- enlarged, max(other.width, other.height) > long_edge do
      assert other.scale == 1
      assert dimensions(other.baseline_png) == {other.width, other.height}
    end
  end

  test "max_regions caps the number of regions" do
    {baseline, current} = pair(3)

    {:ok, %{regions: all}} = SnappyImageDiff.region_crops(baseline, current, merge_distance: 0)
    assert length(all) > 1

    {:ok, %{regions: capped}} =
      SnappyImageDiff.region_crops(baseline, current, merge_distance: 0, max_regions: 1)

    assert capped == Enum.take(all, 1)
  end

  test "padding widens the crop rectangle" do
    {baseline, current} = pair(3)

    {:ok, %{regions: [tight | _]}} = SnappyImageDiff.region_crops(baseline, current, padding: 0)
    {:ok, %{regions: [padded | _]}} = SnappyImageDiff.region_crops(baseline, current, padding: 10)

    assert padded.width > tight.width
    assert padded.height > tight.height
  end

  test "coverage above max_coverage returns coverage without regions" do
    {baseline, current} = pair(3)

    assert {:ok, %{coverage: coverage, regions: []}} =
             SnappyImageDiff.region_crops(baseline, current, max_coverage: 0)

    assert coverage > 0.0
  end

  test "integer max_coverage is accepted" do
    {baseline, current} = pair(3)

    assert {:ok, %{regions: [_ | _]}} =
             SnappyImageDiff.region_crops(baseline, current, max_coverage: 1)
  end

  test "dimension mismatch" do
    assert SnappyImageDiff.region_crops(
             File.read!("test/fixtures/6a.png"),
             File.read!("test/fixtures/6a_cropped.png")
           ) == {:error, :dimension_mismatch}
  end

  test "rejects a PNG whose header claims more than the pixel cap" do
    png = File.read!("test/fixtures/1a.png")
    huge = header_only(100_000, 100_000)

    assert SnappyImageDiff.region_crops(huge, png) == {:error, :too_large}
    assert SnappyImageDiff.region_crops(png, huge) == {:error, :too_large}
  end

  test "rejects non-PNG input" do
    png = File.read!("test/fixtures/1a.png")

    assert SnappyImageDiff.region_crops(png, "nope") == {:error, :decode_error}
  end

  test "rejects unknown and invalid options" do
    png = File.read!("test/fixtures/1a.png")

    assert_raise ArgumentError, fn -> SnappyImageDiff.region_crops(png, png, bogus: 1) end
    assert_raise ArgumentError, fn -> SnappyImageDiff.region_crops(png, png, threshold: 256) end
    assert_raise ArgumentError, fn -> SnappyImageDiff.region_crops(png, png, padding: -1) end

    assert_raise ArgumentError, fn ->
      SnappyImageDiff.region_crops(png, png, max_coverage: -0.1)
    end

    assert_raise ArgumentError, fn -> SnappyImageDiff.region_crops(png, png, enlarge_to: 0) end

    assert_raise ArgumentError, fn ->
      SnappyImageDiff.region_crops(png, png, enlarge_below: -1)
    end
  end
end
