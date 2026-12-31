; A button next to each test.
((test "test" @run name: (string (content) @PEAK_TEST)) @_test
  (#set! tag peak-test))
((describe "describe" @run name: (string (content) @PEAK_TEST)) @_describe
  (#set! tag peak-test))
