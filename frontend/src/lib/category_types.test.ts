import { describe, expect, it } from "vitest"
import { ALL_CATEGORY_TYPES } from "@/bindings/category_type_groups"
import { groupForType } from "./category_types"

describe("CATEGORY_TYPE_GROUPS", () => {
  it.each(ALL_CATEGORY_TYPES)("has a group for %s", (type) => {
    expect(groupForType(type)).toBeDefined()
  })
})
