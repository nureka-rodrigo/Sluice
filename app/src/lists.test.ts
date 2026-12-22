import assert from "node:assert/strict";
import { test } from "node:test";
import { countryName, countryOf, isListed, parseCountries, parseHosts, parseIp } from "./lists.ts";

test("addresses as numbers", () => {
  assert.deepEqual(parseIp("1.0.0.255"), { v4: 16777471 });
  assert.deepEqual(parseIp("::ffff:1.0.0.255"), { v4: 16777471 });
  assert.deepEqual(parseIp("::ffff:100:ff"), { v4: 16777471 });
  assert.deepEqual(parseIp("2001:db8::1"), { v6: 0x20010db800000000n });
  assert.deepEqual(parseIp("2001:0DB8:1:2:3:4:5:6"), { v6: 0x20010db800010002n });
  assert.deepEqual(parseIp("fe80::1%12"), { v6: 0xfe80000000000000n });
  for (const bad of ["", "example.com", "1.2.3", "1.2.3.256", "1:2", "1::2::3", "g::1"]) assert.equal(parseIp(bad), null, bad);
});

test("the country of an address", async () => {
  const v6 = (text: string) => (BigInt(text) << 64n).toString();
  const countries = await parseCountries(
    "16777216,16777471,US\n16778240,16779263,AU\nbroken,line\n",
    `${v6("0x20010db800000000")},${v6("0x20010db8ffffffff")},JP\r\n`,
  );
  assert.equal(countryOf(countries, "1.0.0.0"), "US");
  assert.equal(countryOf(countries, "1.0.0.255"), "US");
  assert.equal(countryOf(countries, "1.0.4.1"), "AU");
  assert.equal(countryOf(countries, "1.0.2.0"), null);
  assert.equal(countryOf(countries, "0.0.0.1"), null);
  assert.equal(countryOf(countries, "2001:db8:5::9"), "JP");
  assert.equal(countryOf(countries, "2001:db9::"), null);
  assert.equal(countryName("AU"), "Australia");
});

test("the hosts on the list", async () => {
  const hosts = await parseHosts(
    "# 0.0.0.0 comment.example\n127.0.0.1 localhost\n0.0.0.0 0.0.0.0\n::1 localhost\n0.0.0.0 Ads.Example.com # why\r\n",
  );
  assert.deepEqual([...hosts], ["ads.example.com"]);
  assert.equal(isListed(hosts, "ADS.example.com."), true);
  assert.equal(isListed(hosts, "example.com"), false);
  assert.equal(isListed(hosts, "more.ads.example.com"), false);
});
