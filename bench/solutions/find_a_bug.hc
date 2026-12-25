sym("diff_lines") | find("format!(\"-{}\", o.start)") | replace("format!(\"-{}\", o.end)")
