# Limits from information theory

## The counting argument

There are 2^(8N) files of N bytes. Archives of at most K bytes are fewer than 2^(8K+1). An exact decoder takes each archive to a single file, so at most 2^(8K+1) files can be represented.

For N = 1 GB (2^30) and K = 1 KB (2^10), the fraction of representable files is below 2^(8193 − 8,589,934,592). Practically zero. The claim "any film in 1 KB" is therefore false for every algorithm, including one not yet discovered.

## When 1 GB fits in 1 KB

When the file has a short description: its Kolmogorov complexity K(x) is small. Examples: zeros, a cycle, a counter, the output of a known generator. The mathematical engine looks for exactly these cases. The measured results are in `reports/`.

K(x) is not computable. No search can prove that a file has no shorter description. We can only say that we **did not find** one in the families tried, with the given budget.

## References and external dictionaries

A reference of 1 KB to 1 GB that the receiver already has is not compression of a million to one. The information was transmitted at another time. That is why the total cost includes the database:

    total = archive + base needed for the reconstruction

The same holds for the 370 MB of the accounts: however well they are chosen, they distinguish only as many films as there are keys.

## Why H.264 hardly compresses any further

The video encoder has already removed the visible repetition by prediction, and CABAC has brought the bits close to the entropy of **its model**. A general compressor sees noise. Two sources of gain remain:

1. The structure around the stream: tables, headers, audio.
2. A better probabilistic model than CABAC's for the same binary decisions. The information stays, only the length of the code drops.

The second is what the Experimental engine uses. Its gain is bounded by how far CABAC is from the real distribution: percents, not orders of magnitude.
