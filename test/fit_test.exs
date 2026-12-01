defmodule SnappyImageDiff.FitTest do
  use ExUnit.Case, async: true

  import SnappyImageDiff.PngHelpers

  test "returns the input unchanged when it already fits" do
    png = File.read!("test/fixtures/1a.png")

    assert {:ok, ^png} = SnappyImageDiff.fit(png, 512)
  end

  test "scales landscape images by width" do
    {:ok, png} = SnappyImageDiff.fit(File.read!("test/fixtures/1a.png"), 200)

    assert dimensions(png) == {200, 100}
  end

  test "scales portrait images by height" do
    {:ok, png} = SnappyImageDiff.fit(File.read!("test/fixtures/portrait.png"), 100)

    assert dimensions(png) == {30, 100}
  end

  test "rejects a PNG whose header claims more than the pixel cap" do
    assert SnappyImageDiff.fit(header_only(100_000, 100_000), 1568) == {:error, :too_large}
  end

  test "rejects non-PNG input" do
    jpeg_magic = <<0xFF, 0xD8, 0xFF, 0xE0>>

    assert SnappyImageDiff.fit(jpeg_magic, 1568) == {:error, :decode_error}
  end

  test "requires a positive max_edge" do
    assert_raise FunctionClauseError, fn -> SnappyImageDiff.fit(<<>>, 0) end
  end
end
