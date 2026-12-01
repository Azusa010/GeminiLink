import { describe, expect, it } from "vitest"
import { BridgeHttpError, createRecentEventCache, isMissingEndpoint, normalizeBaseUrl } from "./bridge"

describe("normalizeBaseUrl", () => {
  it("adds http to schemeless local addresses", () => {
    expect(normalizeBaseUrl("127.0.0.1:18790")).toBe("http://127.0.0.1:18790")
  })

  it("strips paths and trailing slashes to the origin", () => {
    expect(normalizeBaseUrl("https://bridge.example.com/api/")).toBe("https://bridge.example.com")
  })
})

describe("isMissingEndpoint", () => {
  it("recognizes unimplemented agent endpoints", () => {
    expect(isMissingEndpoint(new BridgeHttpError("missing", 404))).toBe(true)
    expect(isMissingEndpoint(new BridgeHttpError("unauthorized", 401))).toBe(false)
  })
})

describe("createRecentEventCache", () => {
  it("deduplicates keys and evicts the oldest entries", () => {
    const cache = createRecentEventCache(2)
    expect(cache.add("a")).toBe(true)
    expect(cache.add("a")).toBe(false)
    cache.add("b")
    cache.add("c")
    expect(cache.size()).toBe(2)
    expect(cache.add("a")).toBe(true)
  })
})
