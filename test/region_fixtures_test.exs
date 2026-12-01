defmodule SnappyImageDiff.RegionFixturesTest do
  @moduledoc """
  Default region detection against Tailwind-style renders. See
  test/fixtures/regions/generate.sh; each fixture is the base page with one change.
  """
  use ExUnit.Case, async: true

  @dir "test/fixtures/regions"
  @padding 24
  @rects @dir |> Path.join("rects.exs") |> Code.eval_file() |> elem(0)

  defp png(name), do: File.read!(Path.join(@dir, "#{name}.png"))

  defp regions_for(variant) do
    {:ok, result} = SnappyImageDiff.region_crops(png("base"), png(variant))
    result
  end

  defp covers?(region, id) do
    %{x: x, y: y, width: w, height: h} = @rects[id]

    region.x <= floor(x) and region.y <= floor(y) and
      region.x + region.width >= ceil(x + w) and region.y + region.height >= ceil(y + h)
  end

  # The crop should be the element plus padding and a few pixels of rendering
  # spill (rings, anti-aliasing), not a large slice of the page around it.
  defp tight?(region, id, spill \\ 4) do
    %{width: w, height: h} = @rects[id]

    region.width <= ceil(w) + 2 * (@padding + spill) and
      region.height <= ceil(h) + 2 * (@padding + spill)
  end

  test "identical renders have no regions" do
    assert SnappyImageDiff.region_crops(png("base"), png("base")) ==
             {:ok, %{coverage: 0.0, regions: []}}
  end

  test "rendering noise and isolated speckles produce no regions" do
    assert regions_for("noise") == %{coverage: 0.0, regions: []}
  end

  test "1px border colour change on a card is one region around the card" do
    assert %{regions: [region]} = regions_for("border")
    assert covers?(region, "card-2")
    assert tight?(region, "card-2")
  end

  test "focus ring width change is one region around the button" do
    assert %{regions: [region]} = regions_for("ring")
    assert covers?(region, "primary")
    assert tight?(region, "primary")
  end

  # Text ink does not fill its element box (lines wrap short), so for text the
  # region should sit inside the box plus padding rather than cover it.
  defp within?(region, id, spill \\ 4) do
    %{x: x, y: y, width: w, height: h} = @rects[id]
    margin = @padding + spill

    region.x >= floor(x) - margin and region.y >= floor(y) - margin and
      region.x + region.width <= ceil(x + w) + margin and
      region.y + region.height <= ceil(y + h) + margin
  end

  test "box-shadow softening is detected below the card" do
    assert %{regions: [region]} = regions_for("shadow")
    %{x: x, y: y, width: w, height: h} = @rects["card-3"]

    assert region.x >= floor(x) - @padding - 8 and
             region.x + region.width <= ceil(x + w) + @padding + 8

    assert region.y + region.height >= ceil(y + h)
  end

  test "small text colour change is one region around the paragraph" do
    assert %{regions: [region]} = regions_for("text")
    assert within?(region, "lede")
    assert region.height - 2 * @padding >= @rects["lede"].height - 8
  end

  # Depends on merge_distance bridging the 24-48px gaps between page sections:
  # at 24 this shift splits into strips covering 0.39 of the page; at 64, 0.55.
  test "layout shift exceeds max_coverage and returns no crops" do
    assert %{coverage: coverage, regions: []} = regions_for("layout")
    assert coverage > 0.5
  end

  test "two distant changes are two regions" do
    assert %{regions: [_, _] = regions} = regions_for("two")
    assert Enum.any?(regions, &(covers?(&1, "card-1") and tight?(&1, "card-1")))
    assert Enum.any?(regions, &within?(&1, "legal"))
  end
end
